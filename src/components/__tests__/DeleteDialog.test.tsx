import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string) => key }) }));

import DeleteDialog from '../DeleteDialog';

describe('DeleteDialog', () => {
  it('removes only after confirmation and warns about unsaved changes', () => {
    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    const props = { paths: ['/p/a.md'], onConfirm, onCancel };
    const { rerender } = render(<DeleteDialog {...props} closesUnsaved={false} />);
    expect(screen.queryByText('folderTree.deleteUnsaved')).toBeNull();
    rerender(<DeleteDialog {...props} closesUnsaved />);
    expect(screen.getByText('folderTree.deleteUnsaved')).toBeInTheDocument();
    fireEvent.click(screen.getByText('buttons.cancel'));
    expect(onConfirm).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText('folderTree.deleteConfirm'));
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });
});
