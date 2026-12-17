import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, test, vi } from 'vitest';
import { Button } from '#ui/kit/button';

test('a busy button ignores a press and keeps its name', async () => {
  const press = vi.fn<() => void>();
  render(
    <Button busy icon="again" onClick={press}>
      Check key
    </Button>,
  );
  const button = screen.getByRole('button', { name: 'Check key' });
  await userEvent.click(button);
  await userEvent.keyboard('{Enter} ');
  expect(press).not.toHaveBeenCalled();
  expect(button.getAttribute('aria-busy')).toBe('true');
  expect(button.getAttribute('aria-disabled')).toBe('true');
});

test('a busy button stays enabled, so a browser keeps its focus', () => {
  render(<Button busy>Check key</Button>);
  expect(screen.getByRole('button', { name: 'Check key' }).matches(':disabled')).toBe(false);
});

test('a button that is not busy answers a press once', async () => {
  const press = vi.fn<() => void>();
  render(<Button onClick={press}>Next</Button>);
  await userEvent.click(screen.getByRole('button', { name: 'Next' }));
  expect(press).toHaveBeenCalledTimes(1);
});
