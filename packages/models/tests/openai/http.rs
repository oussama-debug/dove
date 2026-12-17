//! The decider's HTTP reader, fed answers whole, split at every byte, and one byte at a time.

use anyhow::{Result, bail};
use dove_models::openai::{BadReply, MOST_BODY, MOST_HEAD, Reader, Reply};

fn whole(bytes: &[u8]) -> Result<Option<Reply>, BadReply> {
    Reader::default().feed(bytes)
}

/// The answer read whole, checked to read the same when split anywhere and when fed bytewise.
fn read_every_way(bytes: &[u8]) -> Result<Reply> {
    let Some(expected) = whole(bytes)? else {
        bail!("the answer is not whole");
    };
    for at in 0..bytes.len() {
        let (first, second) = bytes.split_at(at);
        let mut reader = Reader::default();
        assert_eq!(reader.feed(first)?, None, "done after {at} bytes");
        assert_eq!(
            reader.feed(second)?.as_ref(),
            Some(&expected),
            "split at {at}"
        );
    }
    let mut reader = Reader::default();
    let mut read = None;
    for (at, byte) in bytes.iter().enumerate() {
        if let Some(reply) = reader.feed(&[*byte])? {
            assert_eq!(at + 1, bytes.len(), "done early");
            read = Some(reply);
        }
    }
    assert_eq!(read.as_ref(), Some(&expected));
    Ok(expected)
}

#[test]
fn a_sized_answer_is_read_with_its_status_and_wait() -> Result<()> {
    let body = r#"{"answers":[]}"#;
    let answer = format!(
        "HTTP/1.1 429 Too Many Requests\r\ncontent-length: {}\r\nRetry-After:  7 \r\nX-Other: a:b\r\n\r\n{body}",
        body.len()
    );
    let reply = read_every_way(answer.as_bytes())?;
    assert_eq!(
        reply,
        Reply {
            status: 429,
            retry_after: Some("7".into()),
            keep_alive: true,
            body: body.as_bytes().to_vec(),
        }
    );
    Ok(())
}

#[test]
fn a_chunked_answer_is_read_past_extensions_and_trailers() -> Result<()> {
    let answer = "HTTP/1.1 200 OK\r\nTransfer-Encoding: Chunked\r\n\r\n\
        5;name=value\r\nhello\r\n007 ; a=\"b;c\"\r\n, world\r\n1\r\n!\r\n\
        0;last\r\nExpires: never\r\nX-Sum: 1\r\n\r\n";
    let reply = read_every_way(answer.as_bytes())?;
    assert_eq!(reply.body, b"hello, world!");
    assert!(reply.keep_alive);
    Ok(())
}

#[test]
fn interim_answers_closing_and_bodiless_statuses_are_understood() -> Result<()> {
    let interim = "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: keep-alive, Close\r\n\r\n{}";
    let reply = read_every_way(interim.as_bytes())?;
    assert_eq!(
        (reply.status, reply.keep_alive, reply.body),
        (200, false, b"{}".to_vec())
    );

    let old = read_every_way(b"HTTP/1.0 200 OK\r\nContent-Length: 0\r\n\r\n")?;
    assert!(!old.keep_alive);
    let empty = read_every_way(b"HTTP/1.1 204 No Content\r\n\r\n")?;
    assert_eq!((empty.status, empty.body.len()), (204, 0));

    let trailing = whole(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}HTTP/1.1")?;
    assert_eq!(trailing.map(|reply| reply.keep_alive), Some(false));
    Ok(())
}

#[test]
fn bad_chunk_sizes_are_refused() {
    let head = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
    for size in [
        "zz",
        "",
        " ",
        "-1",
        "+5",
        "0x5",
        "1 2",
        "00000000000000001",
        ";ext",
    ] {
        let answer = format!("{head}{size}\r\nx\r\n0\r\n\r\n");
        assert_eq!(
            whole(answer.as_bytes()),
            Err(BadReply::ChunkSize),
            "{size:?}"
        );
    }
    let unended = format!("{head}1\r\nxy\r\n0\r\n\r\n");
    assert_eq!(whole(unended.as_bytes()), Err(BadReply::Chunk));
    let long_line = format!("{head}1;{}\r\n", "e".repeat(5_000));
    assert_eq!(whole(long_line.as_bytes()), Err(BadReply::ChunkSize));
}

#[test]
fn a_body_over_four_mebibytes_is_refused_however_it_is_framed() -> Result<()> {
    let over = MOST_BODY + 1;
    let sized = format!("HTTP/1.1 200 OK\r\nContent-Length: {over}\r\n\r\n");
    assert_eq!(whole(sized.as_bytes()), Err(BadReply::TooLarge));

    let one_chunk = format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{over:x}\r\n");
    assert_eq!(whole(one_chunk.as_bytes()), Err(BadReply::TooLarge));

    let mut reader = Reader::default();
    let first = MOST_BODY - 10;
    let start = format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{first:x}\r\n");
    assert_eq!(reader.feed(start.as_bytes())?, None);
    assert_eq!(reader.feed(&vec![b'a'; first])?, None);
    assert_eq!(reader.feed(b"\r\nb\r\n"), Err(BadReply::TooLarge));

    let exactly = format!("HTTP/1.1 200 OK\r\nContent-Length: {MOST_BODY}\r\n\r\n");
    let mut reader = Reader::default();
    assert_eq!(reader.feed(exactly.as_bytes())?, None);
    let reply = reader.feed(&vec![b'a'; MOST_BODY])?;
    assert_eq!(reply.map(|reply| reply.body.len()), Some(MOST_BODY));
    Ok(())
}

#[test]
fn an_unclear_length_is_refused() {
    for headers in [
        "Content-Length: 2\r\nTransfer-Encoding: chunked",
        "Transfer-Encoding: chunked\r\nContent-Length: 2",
        "Content-Length: 2\r\nContent-Length: 3",
        "Transfer-Encoding: gzip, chunked",
        "Transfer-Encoding: chunked\r\nTransfer-Encoding: chunked",
        "Content-Length: +2",
        "Content-Length: 1,2",
        "Content-Length:",
        "Content-Type: application/json",
    ] {
        let answer = format!("HTTP/1.1 200 OK\r\n{headers}\r\n\r\n{{}}");
        assert_eq!(
            whole(answer.as_bytes()),
            Err(BadReply::Framing),
            "{headers:?}"
        );
    }
    let same_twice = whole(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\n{}");
    assert!(matches!(same_twice, Ok(Some(_))));
}

#[test]
fn a_malformed_or_endless_head_is_refused() {
    for head in [
        "HTTP/2 200 OK\r\n",
        "HTTP/1.1 20 OK\r\n",
        "HTTP/1.1 600 Odd\r\n",
        "HTTP/1.1 101 Switching Protocols\r\n",
        "HTTP/1.1 200 OK\r\nNo colon here\r\n",
        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n folded: on\r\n",
        "HTTP/1.1 200 OK\r\nBad Name: x\r\n",
        "HTTP/1.1 200 OK\nContent-Length: 0\n",
    ] {
        let answer = format!("{head}\r\n");
        assert_eq!(whole(answer.as_bytes()), Err(BadReply::Head), "{head:?}");
    }
    let endless = format!("HTTP/1.1 200 OK\r\nX-Long: {}", "a".repeat(MOST_HEAD));
    assert_eq!(whole(endless.as_bytes()), Err(BadReply::LongHead));
}
