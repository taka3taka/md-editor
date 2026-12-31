import { fireEvent, render, screen } from '@testing-library/react';
import { expect, it, vi } from 'vitest';
import ZoomControl from '../ZoomControl';

vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (key: string) => key }) }));

it('zooms, and goes back to 100% from the number', () => {
  const props = { percentage: 300, canZoomIn: false, canZoomOut: true, onZoomIn: vi.fn(), onZoomOut: vi.fn(), onReset: vi.fn() };
  render(<ZoomControl {...props} />);
  expect(screen.getByRole('button', { name: 'tooltips.zoomIn' })).toBeDisabled();
  fireEvent.click(screen.getByRole('button', { name: 'tooltips.zoomOut' }));
  fireEvent.click(screen.getByText('300%'));
  expect(props.onZoomOut).toHaveBeenCalledTimes(1);
  expect(props.onReset).toHaveBeenCalledTimes(1);
});
