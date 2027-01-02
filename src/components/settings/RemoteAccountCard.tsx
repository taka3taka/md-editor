import React, { useCallback, useEffect, useState } from 'react';
import { Alert, Box, Button, Card, CardContent, Link, Typography } from '@mui/material';
import { openUrl } from '@tauri-apps/plugin-opener';
import { useTranslation } from 'react-i18next';
import { getRemoteAccount, loginRemote, logoutRemote, type RemoteAccount } from '../../api/remoteApi';

const LOOK_MS = 3000;
/** The same as `ASKING_MINUTES` of the accounts. */
const PATIENCE_MS = 10 * 60_000;

/** The account this Mac belongs to. Not shown when the relay has none. */
const RemoteAccountCard: React.FC = () => {
  const { t, i18n } = useTranslation();
  const [account, setAccount] = useState<RemoteAccount | null>(null);
  /** Shown until the browser is done. */
  const [code, setCode] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [leaving, setLeaving] = useState(false);

  const look = useCallback(async () => {
    const found = await getRemoteAccount();
    setAccount(found);
    if (found?.me) setCode('');
  }, []);
  useEffect(() => { look().catch((e) => setError(String(e))); }, [look]);

  useEffect(() => {
    if (!code) return;
    const until = Date.now() + PATIENCE_MS;
    const timer = setInterval(() => {
      if (Date.now() > until) setCode('');
      // The network may be away for a moment
      else void look().catch(() => {});
    }, LOOK_MS);
    return () => clearInterval(timer);
  }, [code, look]);

  const run = async (action: () => Promise<void>) => {
    setError('');
    setBusy(true);
    try { await action(); } catch (e) { setError(String(e)); } finally { setBusy(false); }
  };

  if (!account) return error ? <Alert severity="warning" sx={{ mb: 3 }}>{t('settings.remote.account.unknown')}</Alert> : null;
  const { me, origin, key } = account;
  return (
    <Card sx={{ mb: 3 }}>
      <CardContent>
        <Typography variant="h6" sx={{ mb: 1 }}>{t('settings.remote.account.title')}</Typography>
        {error && <Alert severity="error" sx={{ mb: 2 }}>{error}</Alert>}
        {me ? (
          <>
            <Typography sx={{ mb: 1 }}>{t('settings.remote.account.as', { name: me.name })}</Typography>
            {me.devices.map((device) => (
              <Box key={device.key} sx={{ display: 'flex', gap: 2, py: 0.5, borderTop: 1, borderColor: 'divider' }}>
                <Typography variant="body2" noWrap sx={{ flex: 1, minWidth: 0 }}>{device.name}{device.key === key && ` (${t('settings.remote.account.this')})`}</Typography>
                <Typography variant="body2" color="text.secondary">{device.kind === 'mde' ? 'MD-E' : 'MD-R'}{device.seen !== null && ` · ${new Date(device.seen).toLocaleString(i18n.language, { dateStyle: 'short', timeStyle: 'short' })}`}</Typography>
              </Box>
            ))}
            <Box sx={{ display: 'flex', alignItems: 'center', gap: 2, mt: 1.5 }}>
              <Link component="button" type="button" variant="body2" onClick={() => void openUrl(origin)}>{t('settings.remote.account.manage')}</Link>
              <Box sx={{ flex: 1 }} />
              {leaving && <Typography variant="body2" color="error">{t('settings.remote.account.leaveNote')}</Typography>}
              {leaving && <Button size="small" onClick={() => setLeaving(false)}>{t('buttons.cancel')}</Button>}
              <Button size="small" color="error" disabled={busy} onClick={() => { if (!leaving) { setLeaving(true); return; } setLeaving(false); void run(async () => { await logoutRemote(); await look(); }); }}>{t('settings.remote.account.logout')}</Button>
            </Box>
          </>
        ) : (
          <>
            <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>{t(code ? 'settings.remote.account.compare' : 'settings.remote.account.description')}</Typography>
            {code && <Typography sx={{ mb: 2, fontFamily: 'monospace', fontSize: 28, letterSpacing: 2, textAlign: 'center' }}>{code}</Typography>}
            <Button variant={code ? 'text' : 'outlined'} disabled={busy} onClick={() => void run(async () => setCode(await loginRemote()))}>{t(code ? 'settings.remote.account.again' : 'settings.remote.account.login')}</Button>
          </>
        )}
      </CardContent>
    </Card>
  );
};

export default RemoteAccountCard;
