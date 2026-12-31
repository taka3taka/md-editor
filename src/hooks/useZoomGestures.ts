import { useEffect, useRef, type RefObject } from 'react';

/** How much a pixel of scrolling zooms, and the most that one notch of a mouse wheel counts for. */
const PER_PIXEL = 0.01;
const MAX_DELTA = 10;
/** Scrolling after a longer pause starts from the zoom on screen again. */
const PAUSE_MS = 300;

/** Zooms by pinching on the trackpad, and by scrolling with Cmd or Ctrl held. */
export const useZoomGestures = (view: RefObject<HTMLElement | null>, zoom: number, setZoom?: (zoom: number) => void) => {
  const latest = useRef({ zoom, setZoom });
  latest.current = { zoom, setZoom };

  useEffect(() => {
    const element = view.current;
    if (!element) return;
    // The zoom on screen goes in steps, so what was scrolled is added up here
    let exact = 1;
    let last = -Infinity;
    const onWheel = (event: WheelEvent) => {
      if (!event.ctrlKey && !event.metaKey) return;
      event.preventDefault();
      event.stopPropagation();
      if (event.timeStamp - last > PAUSE_MS) exact = latest.current.zoom;
      last = event.timeStamp;
      exact *= Math.exp(-Math.max(-MAX_DELTA, Math.min(MAX_DELTA, event.deltaY)) * PER_PIXEL);
      latest.current.setZoom?.(exact);
    };
    // Only WebKit has these; elsewhere a pinch arrives as scrolling with Ctrl
    let start = 1;
    const onStart = (event: Event) => {
      event.preventDefault();
      start = latest.current.zoom;
    };
    const onChange = (event: Event) => {
      event.preventDefault();
      latest.current.setZoom?.(start * (event as Event & { scale: number }).scale);
    };
    // Before the editor, which would scroll
    const options = { capture: true, passive: false };
    element.addEventListener('wheel', onWheel, options);
    element.addEventListener('gesturestart', onStart, options);
    element.addEventListener('gesturechange', onChange, options);
    return () => {
      element.removeEventListener('wheel', onWheel, options);
      element.removeEventListener('gesturestart', onStart, options);
      element.removeEventListener('gesturechange', onChange, options);
    };
  }, [view]);
};
