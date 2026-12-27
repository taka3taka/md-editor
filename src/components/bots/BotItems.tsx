import React, { useState } from 'react';
import { Box, Button, ButtonBase, Link, TextField } from '@mui/material';
import { KeyboardArrowDown, KeyboardArrowRight } from '@mui/icons-material';
import { useTranslation } from 'react-i18next';
import { answerBot, setBotItem, type Bot, type BotItem } from '../../api/botApi';
import { botStore } from '../../utils/botStore';
import { Lines, Nothing, Section, useAct, useTime } from './parts';

const isClosed = ({ status }: BotItem) => status === 'done' || status === 'canceled';

/** A question of the bot, answered with one press or in words. */
const Question: React.FC<{ bot: Bot; item: BotItem }> = ({ bot, item }) => {
  const { t } = useTranslation();
  const { act, waiting, problem } = useAct();
  const [text, setText] = useState('');
  const { question } = item;
  if (!question) return null;
  const answer = (words: string) => act(async () => {
    // The conversation goes on with the answer when it opens
    if (await answerBot(bot.id, question.id, words)) botStore.openChat(bot);
  });
  return (
    <Box component="form" onSubmit={(e: React.FormEvent) => { e.preventDefault(); void answer(text); }} sx={{ py: 1, borderLeft: 3, borderColor: 'warning.main', pl: 1.5, my: 0.75 }}>
      <Box sx={{ fontSize: '0.75rem', color: 'text.secondary' }}>#{item.number} {item.title}</Box>
      <Lines>{question.text}</Lines>
      <Box sx={{ display: 'flex', flexWrap: 'wrap', gap: 0.75, mt: 0.75 }}>
        {question.options.map((option, at) => (
          <Button key={at} size="small" variant={at === question.recommended ? 'contained' : 'outlined'} disabled={waiting} onClick={() => void answer(option)} sx={{ textTransform: 'none', textAlign: 'left' }}>
            {at === question.recommended ? t('bots.recommended', { option }) : option}
          </Button>
        ))}
      </Box>
      <Box sx={{ display: 'flex', gap: 0.75, mt: 0.75 }}>
        <TextField size="small" fullWidth multiline maxRows={6} value={text} onChange={(e) => setText(e.target.value)} placeholder={t('bots.answerWords')} slotProps={{ htmlInput: { 'aria-label': t('bots.answerWords') } }} />
        <Button type="submit" size="small" disabled={waiting || !text.trim()} sx={{ flexShrink: 0 }}>{t('bots.answer')}</Button>
      </Box>
      {problem}
    </Box>
  );
};

const ItemRow: React.FC<{ bot: Bot; item: BotItem }> = ({ bot, item }) => {
  const { t } = useTranslation();
  const time = useTime();
  const { act, waiting, problem } = useAct();
  const [open, setOpen] = useState(false);
  const change = (status: BotItem['status']) => <Button key={status} size="small" disabled={waiting} onClick={() => void act(() => setBotItem(bot.id, item.number, status))}>{t(`bots.set_${status}`)}</Button>;
  return (
    <Box sx={{ borderBottom: 1, borderColor: 'divider' }}>
      <ButtonBase aria-expanded={open} onClick={() => setOpen(!open)} sx={{ width: '100%', justifyContent: 'flex-start', alignItems: 'baseline', gap: 1, py: 0.625, fontSize: '0.8125rem', textAlign: 'left' }}>
        {open ? <KeyboardArrowDown sx={{ fontSize: 16, alignSelf: 'center' }} /> : <KeyboardArrowRight sx={{ fontSize: 16, alignSelf: 'center' }} />}
        <Box component="span" sx={{ color: 'text.secondary', minWidth: 28 }}>#{item.number}</Box>
        <Box component="span" sx={{ flex: 1, minWidth: 0, overflowWrap: 'anywhere' }}>
          {item.title}
          {item.note && <Box component="span" sx={{ color: 'text.secondary' }}> — {item.note}</Box>}
          {item.untold && <Box component="span" sx={{ color: 'warning.main', fontSize: '0.75rem' }}> {t('bots.untold')}</Box>}
        </Box>
        <Box component="span" sx={{ color: 'text.secondary', fontSize: '0.75rem', whiteSpace: 'nowrap' }}>{t(`bots.status_${item.status}`)}</Box>
      </ButtonBase>
      {open && (
        <Box sx={{ pl: 3, pb: 1 }}>
          {item.description && <Lines>{item.description}</Lines>}
          {item.events.map((event, at) => (
            <Box key={at} sx={{ mt: 0.5 }}>
              <Box component="span" sx={{ fontSize: '0.6875rem', color: 'text.secondary' }}>{time(event.at)} {event.actor === 'owner' ? t('bots.you') : bot.name}</Box>
              <Lines muted>{event.body}</Lines>
            </Box>
          ))}
          <Box sx={{ mt: 0.5, ml: -0.5 }}>{isClosed(item) ? change('planned') : [change('done'), change('canceled')]}</Box>
          {problem}
        </Box>
      )}
    </Box>
  );
};

/** The work of the bot, its questions first. */
const BotItems: React.FC<{ bot: Bot; items: BotItem[] }> = ({ bot, items }) => {
  const { t } = useTranslation();
  const [all, setAll] = useState(false);
  const asked = items.filter(({ question }) => question);
  const open = items.filter((item) => !item.question && !isClosed(item));
  const closed = items.filter(isClosed);
  return (
    <>
      {asked.length > 0 && <Section title={t('bots.needsYou', { count: asked.length })}>{asked.map((item) => <Question key={item.question!.id} bot={bot} item={item} />)}</Section>}
      <Section title={t('bots.items')}>
        {open.map((item) => <ItemRow key={item.number} bot={bot} item={item} />)}
        {open.length === 0 && <Nothing>{t('bots.noItems')}</Nothing>}
        {closed.length > 0 && <Link component="button" onClick={() => setAll(!all)} sx={{ fontSize: '0.75rem', mt: 0.5 }}>{t(all ? 'bots.hideClosed' : 'bots.showClosed', { count: closed.length })}</Link>}
        {all && closed.map((item) => <ItemRow key={item.number} bot={bot} item={item} />)}
      </Section>
    </>
  );
};

export default BotItems;
