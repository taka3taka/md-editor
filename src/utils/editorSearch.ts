const OPEN_SEARCH = 'editorSearchRequested';

/** Opens the search of the editor on screen, for the button in the header. */
export const requestSearch = () => window.dispatchEvent(new Event(OPEN_SEARCH));

export const onSearchRequest = (listener: () => void) => {
  window.addEventListener(OPEN_SEARCH, listener);
  return () => window.removeEventListener(OPEN_SEARCH, listener);
};
