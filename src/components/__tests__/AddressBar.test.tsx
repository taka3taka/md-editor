import { beforeEach, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import AddressBar from '../AddressBar';

vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string) => key }) }));

const onResolve = vi.fn();
const onOpenFile = vi.fn();
const onOpenFolder = vi.fn();
const bar = (path?: string) => <AddressBar path={path} onResolve={onResolve} onOpenFile={onOpenFile} onOpenFolder={onOpenFolder} />;
const input = () => screen.getByRole<HTMLInputElement>('textbox', { name: 'address.label' });
const enter = (text: string) => {
  fireEvent.change(input(), { target: { value: text } });
  fireEvent.keyDown(input(), { key: 'Enter' });
};

beforeEach(() => vi.resetAllMocks());

it('follows the file on screen', () => {
  const { rerender } = render(bar('/a/one.md'));
  expect(input()).toHaveValue('/a/one.md');
  fireEvent.change(input(), { target: { value: '/x' } });
  rerender(bar('/a/two.md'));
  expect(input()).toHaveValue('/a/two.md');
  rerender(bar());
  expect(input()).toHaveValue('');
});

it('opens a file at its line, and a folder', async () => {
  render(bar('/a/one.md'));
  onResolve.mockResolvedValueOnce({ path: '/a/two.md', isDirectory: false, line: 12 });
  enter('two.md:12');
  await waitFor(() => expect(onOpenFile).toHaveBeenCalledWith('/a/two.md', 12));
  expect(onResolve).toHaveBeenCalledWith('two.md:12');
  onResolve.mockResolvedValueOnce({ path: '/b', isDirectory: true, line: null });
  enter('/b');
  await waitFor(() => expect(onOpenFolder).toHaveBeenCalledWith('/b'));
  expect(onOpenFile).toHaveBeenCalledTimes(1);
});

it('tells that there is no such file, and keeps what was typed', async () => {
  render(bar('/a/one.md'));
  onResolve.mockResolvedValue(null);
  enter('/missing');
  expect(await screen.findByRole('alert')).toBeInTheDocument();
  expect(input()).toHaveValue('/missing');
  fireEvent.change(input(), { target: { value: '/missing2' } });
  expect(screen.queryByRole('alert')).toBeNull();
  fireEvent.keyDown(input(), { key: 'Escape' });
  expect(input()).toHaveValue('/a/one.md');
});

it('does nothing for an empty one or while Japanese is converted', () => {
  render(bar());
  enter('  ');
  fireEvent.change(input(), { target: { value: '/a' } });
  fireEvent.keyDown(input(), { key: 'Enter', isComposing: true });
  expect(onResolve).not.toHaveBeenCalled();
});
