import { Button } from './button';
import { Icon } from './icon';

export default { title: 'Kit' };

export const Buttons = {
  render: () => (
    <div className="flex flex-col items-start gap-3">
      <div className="flex items-center gap-2">
        <Button>Replace</Button>
        <Button tone="primary">Use these keys</Button>
        <Button tone="quiet">Remove</Button>
        <Button tone="danger">Delete 43 runs</Button>
        <Button tone="destroy">Delete run</Button>
        <Button icon="more" tone="quiet" aria-label="More for this run" />
      </div>
      <div className="flex items-center gap-2">
        <Button size="large" tone="primary">
          Open System Settings
        </Button>
        <Button size="large" tone="quiet">
          Do this later
        </Button>
        <Button size="large" tone="primary" busy>
          Check key
        </Button>
        <Button busy>Replace</Button>
        <Button disabled tone="quiet">
          Remove
        </Button>
      </div>
    </div>
  ),
};

export const Icons = {
  render: () => (
    <div className="flex gap-3">
      <span className="text-ok">
        <Icon name="done" />
      </span>
      <span className="text-bad">
        <Icon name="failed" />
      </span>
      <span className="text-warn">
        <Icon name="question" />
      </span>
      <span className="text-muted">
        <Icon name="stop" />
      </span>
    </div>
  ),
};
