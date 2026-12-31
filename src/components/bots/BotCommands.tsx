import React, { useEffect, useState } from 'react';
import { Box, Button, TextField } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { addCommand, removeCommand, type Bot, type BotCommand } from '../../api/botApi';
import { Nothing, Section, useAct } from './parts';

/** What the runs of a bot may start besides reading. Only the user can add to it. */
const BotCommands: React.FC<{ bot: Bot; commands: BotCommand[] }> = ({ bot, commands }) => {
  const { t } = useTranslation();
  const { act, waiting, problem } = useAct();
  const [command, setCommand] = useState('');
  useEffect(() => setCommand(''), [bot.id]);
  const add = async (event: React.FormEvent) => {
    event.preventDefault();
    if (await act(() => addCommand(bot.id, command))) setCommand('');
  };
  return (
    <Section title={t('bots.commands')}>
      {commands.map((one) => (
        <Box key={one.id} sx={{ display: 'flex', alignItems: 'center', gap: 1, fontSize: '0.75rem', borderBottom: 1, borderColor: 'divider', minHeight: 36 }}>
          <Box sx={{ flex: 1, minWidth: 0 }}>
            <Box component="code" sx={{ overflowWrap: 'anywhere' }}>{one.command}</Box>
            {one.changed && <Box sx={{ color: 'error.main' }}>{t('bots.commandChanged')}</Box>}
          </Box>
          {one.changed && <Button size="small" disabled={waiting} onClick={() => void act(() => addCommand(bot.id, one.command))}>{t('bots.commandAgain')}</Button>}
          <Button size="small" disabled={waiting} onClick={() => void act(() => removeCommand(bot.id, one.id))}>{t('bots.disallow')}</Button>
        </Box>
      ))}
      <Nothing>{t('bots.commandsNote')}</Nothing>
      <Box component="form" onSubmit={(event) => void add(event)} sx={{ display: 'flex', gap: 1, alignItems: 'center' }}>
        <TextField size="small" fullWidth label={t('bots.command')} value={command} onChange={(e) => setCommand(e.target.value)} required
          slotProps={{ htmlInput: { maxLength: 500, spellCheck: false, autoCapitalize: 'off', autoCorrect: 'off' } }} />
        <Button type="submit" size="small" disabled={waiting}>{t('bots.commandAdd')}</Button>
      </Box>
      {problem}
    </Section>
  );
};

export default BotCommands;
