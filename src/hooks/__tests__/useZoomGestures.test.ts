import { renderHook } from '@testing-library/react';
import { expect, it, vi } from 'vitest';
import { useZoomGestures } from '../useZoomGestures';

const setup = (zoom = 1) => {
  const element = document.createElement('div');
  const setZoom = vi.fn();
  renderHook(() => useZoomGestures({ current: element }, zoom, setZoom));
  const send = (type: string, values: object) => {
    const event = Object.assign(new Event(type, { cancelable: true }), values);
    element.dispatchEvent(event);
    return event;
  };
  return { setZoom, send };
};

it('leaves plain scrolling alone and zooms with Cmd or Ctrl', () => {
  const { setZoom, send } = setup();
  expect(send('wheel', { deltaY: -10 }).defaultPrevented).toBe(false);
  expect(setZoom).not.toHaveBeenCalled();
  expect(send('wheel', { deltaY: -2, metaKey: true }).defaultPrevented).toBe(true);
  send('wheel', { deltaY: -2, ctrlKey: true });
  // Adds up, although the zoom on screen has not changed yet
  expect(setZoom.mock.lastCall![0]).toBeCloseTo(Math.exp(0.04));
  send('wheel', { deltaY: 500, metaKey: true });
  expect(setZoom.mock.lastCall![0]).toBeCloseTo(Math.exp(-0.06));
});

it('follows a pinch from the zoom it started at', () => {
  const { setZoom, send } = setup(1.5);
  send('gesturestart', { scale: 1 });
  send('gesturechange', { scale: 1.2 });
  expect(setZoom.mock.lastCall![0]).toBeCloseTo(1.8);
});
