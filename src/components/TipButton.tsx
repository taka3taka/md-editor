import React from 'react';
import { IconButton, Tooltip, type IconButtonProps } from '@mui/material';

/** A button with only an icon. Tells what it does when the mouse is over it: `title` alone is not shown reliably in the window of the app. */
const TipButton: React.FC<IconButtonProps & { label: string }> = ({ label, ...props }) => {
  const button = <IconButton size="small" aria-label={label} {...props} />;
  // A disabled button tells nothing about the mouse
  return <Tooltip title={label}>{props.disabled === undefined ? button : <span>{button}</span>}</Tooltip>;
};

export default TipButton;
