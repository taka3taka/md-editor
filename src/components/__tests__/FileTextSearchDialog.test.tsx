import { act, render, screen, fireEvent } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { FoundFiles, FoundText } from '../../api/desktopApi';
import FileTextSearchDialog from '../search/FileTextSearchDialog';

vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string, options?: { count: number }) => (options ? `${key} ${options.count}` : key) }) }));

const files: FoundText[] = [{ path: '/project/docs/plan.md', lines: [{ number: 12, parts: ['see ', 'a+b', ''] }], count: 3 }];
const props = (result: Partial<FoundFiles> = {}) => ({
  open: true, onClose: vi.fn(), rootPath: '/project', onStop: vi.fn(), onOpenFile: vi.fn(),
  onPickFolder: vi.fn().mockResolvedValue('/other'),
  onSearch: vi.fn().mockResolvedValue({ files: [], incomplete: false, ...result }),
});
const type = (name: string, value: string) => fireEvent.change(screen.getByRole('textbox', { name: `textSearch.${name}` }), { target: { value } });
const press = (name: string) => fireEvent.click(screen.getByRole('button', { name: `textSearch.${name}` }));

describe('FileTextSearchDialog', () => {
  it('searches only when asked to, and opens the line that is picked', async () => {
    const given = props({ files });
    render(<FileTextSearchDialog {...given} />);
    expect(screen.getByRole('button', { name: 'textSearch.search' })).toBeDisabled();
    type('words', 'a+b');
    await act(() => new Promise((resolve) => { setTimeout(resolve, 400); }));
    expect(given.onSearch).not.toHaveBeenCalled();
    press('search');
    fireEvent.click(await screen.findByRole('button', { name: /12/ }));
    expect(given.onSearch).toHaveBeenCalledExactlyOnceWith({ folder: '/project', words: 'a+b', mode: 'all', exclude: '', name: '', extensions: '', days: null, matchCase: false, flat: false, hidden: false });
    expect(given.onOpenFile).toHaveBeenCalledExactlyOnceWith('/project/docs/plan.md', 12);
    expect(document.querySelector('mark')).toHaveTextContent('a+b');
    expect(screen.getByText('docs')).toBeInTheDocument();
    expect(screen.getByText('textSearch.moreLines 2')).toBeInTheDocument();
    expect(screen.getByRole('status')).toHaveTextContent('textSearch.found 1');
  });

  it('finds by the name alone, and opens the file without a line', async () => {
    const given = props({ files: [{ path: '/project/plan.md', lines: [], count: 0 }] });
    render(<FileTextSearchDialog {...given} />);
    type('name', 'plan');
    press('search');
    fireEvent.click(await screen.findByRole('button', { name: /plan.md/ }));
    expect(given.onOpenFile).toHaveBeenCalledExactlyOnceWith('/project/plan.md');
  });

  it('sends the folder and the conditions that were chosen, and goes back to the first ones', async () => {
    const given = props();
    render(<FileTextSearchDialog {...given} />);
    type('words', 'a');
    type('exclude', 'b');
    type('extensions', 'md');
    press('pickFolder');
    await vi.waitFor(() => expect(screen.getByRole('textbox', { name: 'textSearch.folder' })).toHaveValue('/other'));
    fireEvent.click(screen.getByRole('checkbox', { name: 'textSearch.subfolders' }));
    fireEvent.mouseDown(screen.getByRole('combobox', { name: /textSearch.mode/ }));
    fireEvent.click(screen.getByRole('option', { name: 'textSearch.modes.pattern' }));
    fireEvent.mouseDown(screen.getByRole('combobox', { name: /textSearch.changed/ }));
    fireEvent.click(screen.getByRole('option', { name: 'textSearch.lastDays 7' }));
    press('search');
    expect(await screen.findByText('textSearch.empty 0')).toBeInTheDocument();
    expect(given.onSearch).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ folder: '/other', exclude: 'b', extensions: 'md', mode: 'pattern', days: 7, flat: true }));
    press('reset');
    expect(screen.getByRole('textbox', { name: 'textSearch.folder' })).toHaveValue('/project');
    expect(screen.getByRole('textbox', { name: 'textSearch.words' })).toHaveValue('');
  });

  it('can be stopped, and does not start twice', async () => {
    const given = props();
    let finish: (found: FoundFiles) => void = () => {};
    given.onSearch.mockReturnValue(new Promise((resolve) => { finish = resolve; }));
    render(<FileTextSearchDialog {...given} />);
    type('words', 'a');
    press('search');
    fireEvent.submit(document.querySelector('form')!);
    expect(given.onSearch).toHaveBeenCalledTimes(1);
    press('stop');
    expect(given.onStop).toHaveBeenCalledTimes(1);
    await act(async () => finish({ files: [], incomplete: true }));
    expect(screen.getByRole('status')).toHaveTextContent('textSearch.incomplete');
    expect(screen.getByRole('status')).not.toHaveTextContent('textSearch.empty');
  });

  it.each([['Invalid pattern', 'invalidPattern'], ['Folder not found', 'noFolder'], ['other', 'failed']])('tells about the error %s', async (error, message) => {
    const given = props();
    given.onSearch.mockRejectedValue(error);
    render(<FileTextSearchDialog {...given} />);
    type('words', '(');
    press('search');
    expect(await screen.findByText(`textSearch.${message}`)).toBeInTheDocument();
  });

  it('keeps the conditions and what was found while it is closed', async () => {
    const given = props({ files });
    const { rerender } = render(<FileTextSearchDialog {...given} />);
    type('words', 'a');
    press('search');
    await screen.findByText('plan.md');
    rerender(<FileTextSearchDialog {...given} open={false} />);
    rerender(<FileTextSearchDialog {...given} />);
    expect(screen.getByText('plan.md')).toBeInTheDocument();
    expect(screen.getByRole('textbox', { name: 'textSearch.words' })).toHaveValue('a');
    expect(given.onSearch).toHaveBeenCalledTimes(1);
  });
});
