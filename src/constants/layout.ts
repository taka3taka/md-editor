/** Shared layout constants for panels and sidebars. */

/** Default width of the left sidebar (vertical tabs / folder tree / merged). */
export const SIDEBAR_WIDTH_PX = 280;

/** Minimum user-resizable width of the vertical-tab sidebar. */
export const SIDEBAR_WIDTH_MIN_PX = 180;

/** Maximum user-resizable width of the vertical-tab sidebar. */
export const SIDEBAR_WIDTH_MAX_PX = 480;

/**
 * Dragging the sidebar's right edge narrower than this unpins the sidebar
 * (switches to the hover/auto-hide overlay), Arc-style. Between this and
 * SIDEBAR_WIDTH_MIN_PX the width just clamps to the minimum.
 */
export const SIDEBAR_COLLAPSE_THRESHOLD_PX = 120;

/** Clamp a sidebar width to the user-resizable bounds. */
export const clampSidebarWidth = (width: number): number => {
  if (!Number.isFinite(width)) return SIDEBAR_WIDTH_PX;
  return Math.min(SIDEBAR_WIDTH_MAX_PX, Math.max(SIDEBAR_WIDTH_MIN_PX, width));
};

/** Divider thickness between the resizable sidebar sections. */
export const SIDEBAR_DIVIDER_HEIGHT_PX = 4;

/** Width of the outline and folder-tree drawer overlays. */
export const DRAWER_WIDTH_PX = 280;

/** Delay used to wait for a layout settle before focusing Monaco or dispatching resize. */
export const LAYOUT_SETTLE_DELAY_MS = 50;

/** Height of the header, which also is the title bar on macOS. */
export const HEADER_HEIGHT_PX = 36;

/** A row with buttons below the header. Of one height, so that those of the panels are in line. */
export const PANEL_ROW_SX = {
  display: 'flex', alignItems: 'center', flexShrink: 0, minHeight: 32, boxSizing: 'border-box', px: 1,
  '& .MuiIconButton-root': { p: 0.5 },
  '& .MuiIconButton-root .MuiSvgIcon-root': { fontSize: 18 },
} as const;

/** Room for the window buttons of macOS, at the left of whatever reaches the top of the window. */
export const WINDOW_BUTTONS_PX = 82;

/** The narrow bar with the buttons of a preview. */
export const PREVIEW_BAR_SX = {
  display: 'flex',
  justifyContent: 'flex-end',
  alignItems: 'center',
  flexShrink: 0,
  height: 28,
  boxSizing: 'border-box',
  px: 1,
  borderBottom: 1,
  borderColor: 'divider',
  '& .MuiIconButton-root': { p: 0.5 },
  '& .MuiSvgIcon-root': { fontSize: 18 },
} as const;
