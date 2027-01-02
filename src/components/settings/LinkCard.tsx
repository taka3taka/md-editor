import React, { useCallback, useEffect, useState } from 'react';
import { Alert, Box, Button, Card, CardContent, Chip, TextField, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { pollLink, removeLink, startLink, useLinks, type LinkKind } from '../../api/linksApi';

const LOOK_MS = 3000;
/** As long as the services wait. */
const PATIENCE_MS = 10 * 60_000;

/** Links the app to one service, which the user allows in the browser. */
const LinkCard: React.FC<{ kind: LinkKind }> = ({ kind }) => {
  const { t } = useTranslation();
  const link = useLinks()?.find((one) => one.kind === kind);
  const [typed, setTyped] = useState<string | null>(null);
  /** Shown until the browser is done. */
  const [code, setCode] = useState('');
  const [busy, setBusy] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const [problem, setProblem] = useState('');
  const base = typed ?? link?.base ?? '';
  const say = useCallback((e: unknown) => setProblem(String(e) === 'badAddress' ? t('links.badAddress') : String(e)), [t]);

  useEffect(() => {
    if (!code) return;
    const until = Date.now() + PATIENCE_MS;
    let asking = false;
    const timer = setInterval(() => {
      if (asking) return;
      asking = true;
      pollLink(kind).then((status) => {
        if (status === 'pending' && Date.now() < until) return;
        setCode('');
        if (status !== 'ok') setProblem(t(status === 'denied' ? 'links.denied' : 'links.expired'));
      }, (e) => {
        // The network may be away for a moment
        if (Date.now() > until) { setCode(''); say(e); }
      }).finally(() => { asking = false; });
    }, LOOK_MS);
    return () => clearInterval(timer);
  }, [code, kind, t, say]);

  const run = async (action: () => Promise<void>) => {
    setProblem('');
    setBusy(true);
    try { await action(); } catch (e) { say(e); } finally { setBusy(false); }
  };
  if (!link) return null;
  return (
    <Card sx={{ mb: 2 }}>
      <CardContent>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, mb: 1 }}>
          <Typography variant="h6">{t(`links.${kind}`)}</Typography>
          <Chip size="small" label={t(link.user ? 'links.linked' : 'links.notLinked')} color={link.user ? 'success' : 'default'} variant="outlined" sx={{ borderRadius: '4px' }} />
        </Box>
        <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>{t(`links.${kind}Help`)}</Typography>
        {link.user ? (
          <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
            <Typography variant="body2" sx={{ flex: 1, minWidth: 0, wordBreak: 'break-all' }}>{link.user} ・ {link.base}</Typography>
            {leaving && <Button size="small" onClick={() => setLeaving(false)}>{t('buttons.cancel')}</Button>}
            <Button
              size="small"
              color="error"
              variant={leaving ? 'contained' : 'text'}
              disableElevation
              disabled={busy}
              onClick={() => {
                if (!leaving) { setLeaving(true); return; }
                setLeaving(false);
                void run(async () => { if (!(await removeLink(kind))) setProblem(t('links.notTold')); });
              }}
            >
              {t(leaving ? 'links.removeNow' : 'links.remove')}
            </Button>
          </Box>
        ) : (
          <>
            {code ? (
              <>
                <Typography variant="body2" sx={{ mb: 1 }}>{t('links.compare')}</Typography>
                <Typography sx={{ mb: 2, fontFamily: 'monospace', fontSize: 28, letterSpacing: 2, textAlign: 'center' }}>{code}</Typography>
              </>
            ) : (
              <TextField label={t('links.address')} value={base} onChange={(e) => setTyped(e.target.value)} size="small" fullWidth inputProps={{ spellCheck: false }} sx={{ mb: 1.5 }} />
            )}
            <Button variant={code ? 'text' : 'contained'} disableElevation disabled={busy || !base.trim()} onClick={() => void run(async () => setCode(await startLink(kind, base)))}>{t(code ? 'links.again' : 'links.start')}</Button>
          </>
        )}
        {problem && <Alert severity="error" sx={{ mt: 1.5 }}>{problem}</Alert>}
      </CardContent>
    </Card>
  );
};

export default LinkCard;
