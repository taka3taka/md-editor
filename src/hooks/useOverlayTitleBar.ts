import { useEffect, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { getPlatform } from '../utils/platform';

/**
 * Whether the window buttons of macOS lie on top of the header, which then has
 * to leave room for them. In full screen they are gone. Other systems keep
 * their own title bar.
 */
export const useOverlayTitleBar = () => {
  const [overlay, setOverlay] = useState(() => getPlatform() === 'mac');

  useEffect(() => {
    if (getPlatform() !== 'mac') return;
    let disposed = false;
    let stop: (() => void) | undefined;
    const check = () => getCurrentWindow().isFullscreen()
      .then((fullscreen) => { if (!disposed) setOverlay(!fullscreen); })
      .catch(() => {});
    void check();
    // Entering and leaving full screen changes the size
    getCurrentWindow().onResized(() => { void check(); })
      .then((unlisten) => { if (disposed) unlisten(); else stop = unlisten; })
      .catch(() => {});
    return () => {
      disposed = true;
      stop?.();
    };
  }, []);

  return overlay;
};
