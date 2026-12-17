import { cleanup } from '@testing-library/react';
import { afterEach } from 'vitest';

afterEach(cleanup);

// jsdom has no Web Animations. This one plays on the test's clock as a browser's does: it lands when its
// time is up, can be paused and played on, has no time once cancelled, and plays again from the start
// once landed.
class Played {
  onfinish: (() => void) | null = null;
  playState: AnimationPlayState = 'idle';
  #done = 0;
  #since = 0;
  #timer: ReturnType<typeof setTimeout> | undefined = undefined;
  readonly duration: number;

  constructor(duration: number) {
    this.duration = duration;
    this.play();
  }

  get currentTime() {
    return this.playState === 'idle' ? null : this.#flown();
  }

  #flown() {
    return this.playState === 'running' ? this.#done + Date.now() - this.#since : this.#done;
  }

  play() {
    if (this.playState === 'running') return;
    if (this.#done >= this.duration) this.#done = 0;
    this.#since = Date.now();
    this.playState = 'running';
    this.#timer = setTimeout(() => {
      this.#done = this.duration;
      this.playState = 'finished';
      this.onfinish?.();
    }, this.duration - this.#done);
  }

  pause() {
    this.#done = this.#flown();
    clearTimeout(this.#timer);
    this.playState = 'paused';
  }

  cancel() {
    clearTimeout(this.#timer);
    this.playState = 'idle';
  }
}

Object.defineProperty(Element.prototype, 'animate', {
  configurable: true,
  writable: true,
  value: (_frames: unknown, options: { readonly duration: number }) => new Played(options.duration),
});
