import React, { useState } from 'react';
import { Divider, IconButton, ListItemIcon, ListItemText, Menu, MenuItem, Tooltip } from '@mui/material';
import { AutoAwesome, FileDownloadOutlined, FileUploadOutlined, History } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { AGENTS, AGENT_KINDS, type AgentKind } from '../utils/agents';
import { terminalStore, useTerminalState } from '../utils/terminalStore';
import { exportTerminals } from '../utils/terminalFile';
import { desktopApi } from '../api/desktopApi';

export const AgentIcon: React.FC<{ kind: AgentKind; size?: number; title?: string }> = ({ kind, size = 18, title }) => (
  <AutoAwesome titleAccess={title} sx={{ fontSize: size, color: AGENTS[kind].color }} />
);

const exportToFile = async () => {
  const { success, error } = await desktopApi.exportSettingsFile(exportTerminals(terminalStore.get().tabs), 'md-editor-terminals.json');
  if (!success && error !== 'Export cancelled by user') terminalStore.setTransfer({ error });
};

const importFromFile = async () => {
  const { content, error } = await desktopApi.importSettingsFile();
  if (error !== 'No file selected') terminalStore.setTransfer(error ? { error } : { content });
};

/** Chooses which agent to start in a new terminal, or a file with the terminals to bring back. */
const AgentMenuButton: React.FC<{ size?: 'small' | 'medium' }> = ({ size = 'medium' }) => {
  const { t } = useTranslation();
  const [menu, setMenu] = useState<HTMLElement | null>(null);
  const hasAgents = useTerminalState().tabs.some((tab) => tab.agent);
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
        <Divider />
        <MenuItem dense onClick={() => { setMenu(null); terminalStore.setHistory(true); }}>
          <ListItemIcon><History sx={{ fontSize: 18 }} /></ListItemIcon>
          <ListItemText>{t('history.title')}</ListItemText>
        </MenuItem>
        <MenuItem dense disabled={!hasAgents} onClick={() => { setMenu(null); void exportToFile(); }}>
          <ListItemIcon><FileUploadOutlined sx={{ fontSize: 18 }} /></ListItemIcon>
          <ListItemText>{t('terminal.export')}</ListItemText>
        </MenuItem>
        <MenuItem dense onClick={() => { setMenu(null); void importFromFile(); }}>
          <ListItemIcon><FileDownloadOutlined sx={{ fontSize: 18 }} /></ListItemIcon>
          <ListItemText>{t('terminal.import')}</ListItemText>
        </MenuItem>
      </Menu>
    </>
  );
};

export default AgentMenuButton;
