//! The decider: typed questions about an input, answered with probabilities in one HTTP call. Calls
//! run one after another on a thread of the decider's own, over one kept connection.

use std::fmt;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc as std_mpsc;
use std::thread;
use std::time::Instant;

use dove_agent::ports::Dollars;
use dove_contract::value::ApiKey;
use tokio::sync::oneshot;

use crate::openai::connection::tls::HOST;
use crate::openai::decider::http::{self, Reply};
use crate::openai::decider::pipe::{self, Connect, Kept};
use crate::openai::decider::question::{Answers, Ask, Decided, Input, Questions};
use crate::openai::protocol::fault::{Fault, Operation, Trouble, classify};
use crate::openai::protocol::price::decision_cost;
use crate::openai::protocol::wire::refusal;

/// The model name the composition root passes when its settings name none.
pub const DECIDER_MODEL: &str = "gpt-6-luna";
const PATH: &str = "/v1/decisions";

struct Order {
    body: Vec<u8>,
    by: Instant,
    answer: oneshot::Sender<Result<Reply, Trouble>>,
}

pub struct Decider {
    model: Box<str>,
    orders: std_mpsc::Sender<Order>,
    spent: AtomicU64,
}

impl Decider {
    pub fn new(key: ApiKey, model: &str) -> Self {
        Self::with_connect(key, model, Box::new(pipe::connect))
    }

    /// For tests, which put their own connection in place of the network.
    pub fn with_connect(key: ApiKey, model: &str, connect: Box<Connect>) -> Self {
        let (orders, inbox) = std_mpsc::channel();
        let spawned = thread::Builder::new()
            .name("decider connection".to_owned())
            .spawn(move || serve(&key, Kept::new(connect), &inbox));
        match spawned {
            // With no thread every call fails as not sent, which `ask` reports.
            Ok(_) | Err(_) => {}
        }
        Self {
            model: model.into(),
            orders,
            spent: AtomicU64::new(0),
        }
    }

    /// What every decision so far cost, at the listed prices.
    pub fn spent(&self) -> Dollars {
        Dollars::from_micros(self.spent.load(Ordering::Relaxed))
    }

    /// Answers each question about the input, if the answer comes by `by`. Dropping the future
    /// leaves the call to finish on its own, its answer unread.
    ///
    /// # Errors
    /// A `Fault` from the same table as the planner's, with `Operation::Decide`.
    pub fn ask<'a>(
        &'a self,
        input: &Input,
        questions: &'a Questions,
        by: Instant,
    ) -> impl Future<Output = Result<Answers, Fault>> + Send + 'a {
        let ordered = self.order(input, questions, by);
        async move {
            let reply = ordered?
                .await
                .map_err(|_| decide(Trouble::Lost))?
                .map_err(decide)?;
            self.read(&reply, questions)
        }
    }

    fn order(
        &self,
        input: &Input,
        questions: &Questions,
        by: Instant,
    ) -> Result<oneshot::Receiver<Result<Reply, Trouble>>, Fault> {
        let body = serde_json::to_vec(&Ask::new(&self.model, input, questions))
            .map_err(|_| decide(Trouble::Garbled))?;
        let (answer, answered) = oneshot::channel();
        self.orders
            .send(Order { body, by, answer })
            .map_err(|_| decide(Trouble::NotConnected))?;
        Ok(answered)
    }

    fn read(&self, reply: &Reply, questions: &Questions) -> Result<Answers, Fault> {
        if !(200..300).contains(&reply.status) {
            let error = refusal(
                reply.status,
                reply.retry_after.as_deref(),
                Some(&reply.body),
            );
            return Err(decide(Trouble::Refused(error)));
        }
        let decided: Decided =
            serde_json::from_slice(&reply.body).map_err(|_| decide(Trouble::Garbled))?;
        let cost = decided
            .usage
            .as_ref()
            .map_or(Dollars::from_micros(0), decision_cost);
        self.spent.fetch_add(cost.micros(), Ordering::Relaxed);
        let answers = questions
            .read(decided)
            .ok_or_else(|| decide(Trouble::Garbled))?;
        Ok(Answers { answers, cost })
    }
}

impl fmt::Debug for Decider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Decider")
            .field("model", &self.model)
            .field("spent", &self.spent())
            .finish_non_exhaustive()
    }
}

fn serve(key: &ApiKey, mut kept: Kept, orders: &std_mpsc::Receiver<Order>) {
    for order in orders {
        if order.answer.is_closed() {
            continue;
        }
        let head = http::head(HOST, PATH, key, order.body.len());
        let reply = kept.exchange(&head, &order.body, order.by);
        match order.answer.send(reply) {
            // Nobody waits for it any more.
            Ok(()) | Err(_) => {}
        }
    }
}

fn decide(trouble: Trouble) -> Fault {
    classify(trouble, Operation::Decide)
}
