import { fireEvent, render, screen } from '@testing-library/react';
import { expect, it, vi } from 'vitest';
import FileToolbar, { RefreshButton } from '../FileToolbar';
import { onSearchRequest } from '../../utils/editorSearch';

vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string) => key }) }));

const button = (name: string | RegExp) => screen.getByRole('button', { name });

it('changes how the file is shown', () => {
  const [mode, address, outline, search] = [vi.fn(), vi.fn(), vi.fn(), vi.fn()];
  const stop = onSearchRequest(search);
  const bar = (searchable: boolean) => (
    <FileToolbar viewMode="preview" onViewModeChange={mode} searchable={searchable} addressOpen onAddressToggle={address} outlineActive={false} onOutlineToggle={outline} />
  );
  const { rerender } = render(bar(true));
  expect(screen.getAllByRole('button').map((one) => one.getAttribute('aria-label'))).toEqual(
    ['buttons.previewOnly', 'buttons.editorOnly', 'buttons.splitView', 'address.toggle', 'search.open', 'outline.toggleOutline']);
  expect(button('buttons.previewOnly')).toHaveAttribute('aria-pressed', 'true');
  // The one that is on stays on
  fireEvent.click(button('buttons.previewOnly'));
  expect(mode).not.toHaveBeenCalled();
  fireEvent.click(button('buttons.splitView'));
  expect(mode).toHaveBeenCalledWith('split');
  expect(button('address.toggle')).toHaveAttribute('aria-pressed', 'true');
  fireEvent.click(button('address.toggle'));
  fireEvent.click(button('outline.toggleOutline'));
  fireEvent.click(button('search.open'));
  expect([address, outline, search].map((one) => one.mock.calls.length)).toEqual([1, 1, 1]);
  rerender(bar(false));
  expect(button('search.open')).toBeDisabled();
  stop();
});

it('reads the file on screen again, when there is one', () => {
  const refresh = vi.fn().mockResolvedValue(undefined);
  const { rerender } = render(<RefreshButton disabled onClick={refresh} />);
  expect(button('folderTree.refresh')).toBeDisabled();
  rerender(<RefreshButton disabled={false} onClick={refresh} />);
  fireEvent.click(button('folderTree.refresh'));
  expect(refresh).toHaveBeenCalledOnce();
});
