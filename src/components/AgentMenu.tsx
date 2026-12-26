import React, { useState } from 'react';
import { IconButton, ListItemIcon, ListItemText, Menu, MenuItem, Tooltip } from '@mui/material';
import { AutoAwesome } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { AGENTS, AGENT_KINDS, type AgentKind } from '../utils/agents';
import { terminalStore } from '../utils/terminalStore';

export const AgentIcon: React.FC<{ kind: AgentKind; size?: number; title?: string }> = ({ kind, size = 18, title }) => (
  <AutoAwesome titleAccess={title} sx={{ fontSize: size, color: AGENTS[kind].color }} />
);

/** Chooses which agent to start in a new terminal. */
const AgentMenuButton: React.FC<{ size?: 'small' | 'medium' }> = ({ size = 'medium' }) => {
  const { t } = useTranslation();
  const [menu, setMenu] = useState<HTMLElement | null>(null);
  return (
    <>
      <Tooltip title={t('claude.choose')}>
        <IconButton size={size} color="inherit" aria-label={t('claude.choose')} onClick={(e) => setMenu(e.currentTarget)}>
          <AutoAwesome sx={{ fontSize: size === 'small' ? 18 : 24, color: AGENTS.claude.color }} />
        </IconButton>
      </Tooltip>
      <Menu anchorEl={menu} open={Boolean(menu)} onClose={() => setMenu(null)}>
        {AGENT_KINDS.map((kind) => (
          <MenuItem key={kind} dense onClick={() => { setMenu(null); terminalStore.askAgent(kind); }}>
            <ListItemIcon><AgentIcon kind={kind} /></ListItemIcon>
            <ListItemText>{AGENTS[kind].name}</ListItemText>
          </MenuItem>
        ))}
      </Menu>
    </>
  );
};

export default AgentMenuButton;
