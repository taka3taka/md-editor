import React, { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Card,
  CardContent,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  FormControlLabel,
  Switch,
  TextField,
  Typography,
} from '@mui/material';
import { useTranslation } from 'react-i18next';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import RemoteAccountCard from './RemoteAccountCard';
import {
  allowRemoteTyping,
  answerRemotePhone,
  cancelRemotePairing,
  configureRemote,
  getRemoteStatus,
  onRemoteChanged,
  revokeRemotePhone,
  startRemotePairing,
  type PairingCode,
  type RemoteDevice,
  type RemoteStatus,
} from '../../api/remoteApi';

/** The same as `MAX_DEVICES` on the Rust side. */
const MAX_PHONES = 5;
const QR_SIZE_PX = 240;
/** Empty space around a QR code, in modules. */
const QUIET = 4;

/** Always dark on white, whatever the theme: some cameras do not read the reverse. */
const QrCode: React.FC<{ rows: string[]; label: string }> = ({ rows, label }) => {
  const size = rows.length + QUIET * 2;
  const path = rows.flatMap((row, y) => [...row].map((cell, x) => (cell === '1' ? `M${x + QUIET} ${y + QUIET}h1v1h-1z` : ''))).join('');
  return (
    <svg role="img" aria-label={label} width={QR_SIZE_PX} height={QR_SIZE_PX} viewBox={`0 0 ${size} ${size}`} shapeRendering="crispEdges">
      <rect width={size} height={size} fill="#fff" />
      <path d={path} fill="#000" />
    </svg>
  );
};

/** Settings for showing the terminals on a phone: the relay, and the phones that may look. */
const RemoteTab: React.FC = () => {
  const { t, i18n } = useTranslation();
  const [status, setStatus] = useState<RemoteStatus | null>(null);
  const [relay, setRelay] = useState<string | null>(null);
  const [code, setCode] = useState<PairingCode | null>(null);
  const [removing, setRemoving] = useState<RemoteDevice | null>(null);
  const [allowing, setAllowing] = useState<RemoteDevice | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);

  const refresh = useCallback(() => getRemoteStatus().then(setStatus, (e) => setError(String(e))), []);

  useEffect(() => {
    void refresh();
    const listening = onRemoteChanged(() => void refresh());
    return () => { void listening.then((stop) => stop()); };
  }, [refresh]);

  // A code nobody sees must not stay valid
  useEffect(() => () => { void cancelRemotePairing().catch(() => {}); }, []);

  const run = async (action: () => Promise<unknown>) => {
    setError('');
    setBusy(true);
    try {
      await action();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
      await refresh();
    }
  };

  if (!status) return error ? <Alert severity="error">{error}</Alert> : null;
  const { enabled, host } = status;
  const address = relay ?? status.relay;
  // It ends by itself: used, refused, or too late
  const pairing = host?.pairing ? code : null;
  const asking = host?.asking;

  return (
    <Box>
      <Typography variant="h6" sx={{ mb: 3 }}>{t('settings.remote.title')}</Typography>
      {error && <Alert severity="error" sx={{ mb: 3 }}>{error}</Alert>}

      <Card sx={{ mb: 3 }}>
        <CardContent>
          <FormControlLabel
            control={(
              <Switch
                checked={enabled}
                disabled={busy || (!enabled && !address.trim())}
                onChange={(e) => void run(() => configureRemote(e.target.checked, address))}
              />
            )}
            label={t('settings.remote.enable')}
          />
          <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>{t('settings.remote.enableDescription')}</Typography>
          <TextField
            fullWidth
            size="small"
            label={t('settings.remote.relay')}
            placeholder="relay.example.com"
            helperText={t('settings.remote.relayDescription')}
            value={address}
            disabled={enabled || busy}
            onChange={(e) => setRelay(e.target.value)}
          />
          {enabled && (
            <Alert severity={host?.connection === 'online' ? 'success' : host?.connection === 'connecting' ? 'info' : 'warning'} sx={{ mt: 2 }}>
              {t(`settings.remote.connection.${host?.connection ?? 'failed'}`)}
            </Alert>
          )}
          {host?.connection === 'denied' && (
            <Box sx={{ mt: 2 }}>
              <Typography variant="body2">{t('settings.remote.number')}</Typography>
              <Typography component="code" sx={{ fontFamily: 'monospace', fontSize: 12, wordBreak: 'break-all', userSelect: 'text' }}>{host.number}</Typography>
            </Box>
          )}
        </CardContent>
      </Card>

      {/* Another relay can have other accounts */}
      {host && <RemoteAccountCard key={status.relay} />}

      {host && (
        <Card>
          <CardContent>
            <Typography variant="h6" sx={{ mb: 1 }}>{t('settings.remote.phones')}</Typography>
            <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>{t('settings.remote.phonesDescription')}</Typography>
            {host.devices.map((device) => (
              <Box key={device.key} sx={{ display: 'flex', alignItems: 'center', gap: 2, py: 1, borderTop: 1, borderColor: 'divider' }}>
                <Box sx={{ flex: 1, minWidth: 0 }}>
                  <Typography noWrap>{device.name}</Typography>
                  <Typography variant="body2" color={device.unsaved ? 'error' : 'text.secondary'}>
                    {device.unsaved ? t('settings.remote.unsaved') : device.online ? t('settings.remote.online') : t('settings.remote.added', { date: new Date(device.added).toLocaleString(i18n.language, { dateStyle: 'medium', timeStyle: 'short' }) })}
                  </Typography>
                </Box>
                {!device.unsaved && (
                  <FormControlLabel
                    control={(
                      <Switch
                        size="small"
                        checked={device.mayType}
                        // Taking it away must always be possible
                        disabled={busy && !device.mayType}
                        onChange={(e) => (e.target.checked ? setAllowing(device) : void run(() => allowRemoteTyping(device.key, false)))}
                      />
                    )}
                    label={t('settings.remote.mayType')}
                    slotProps={{ typography: { variant: 'body2' } }}
                  />
                )}
                <Button color="error" size="small" onClick={() => setRemoving(device)}>{t('settings.remote.remove')}</Button>
              </Box>
            ))}
            <Button
              variant="outlined"
              sx={{ mt: 1 }}
              disabled={busy || host.connection !== 'online' || host.devices.length >= MAX_PHONES}
              onClick={() => void run(async () => setCode(await startRemotePairing()))}
            >
              {t('settings.remote.add')}
            </Button>
          </CardContent>
        </Card>
      )}

      <Dialog open={!!pairing} onClose={() => void run(cancelRemotePairing)}>
        {asking ? (
          <>
            <DialogTitle>{t('settings.remote.askTitle', { name: asking.name })}</DialogTitle>
            <DialogContent>
              {t('settings.remote.askDescription')}
              <Typography sx={{ mt: 2, fontSize: 32, letterSpacing: 8, textAlign: 'center', fontVariantNumeric: 'tabular-nums' }}>{asking.number}</Typography>
            </DialogContent>
            <DialogActions>
              <Button onClick={() => void run(() => answerRemotePhone(asking.number, false))}>{t('settings.remote.deny')}</Button>
              <Button variant="contained" onClick={() => void run(() => answerRemotePhone(asking.number, true))}>{t('settings.remote.allow')}</Button>
            </DialogActions>
          </>
        ) : (
          <>
            <DialogTitle>{t('settings.remote.add')}</DialogTitle>
            <DialogContent>
              <Typography variant="body2" sx={{ mb: 2 }}>{t('settings.remote.scan')}</Typography>
              <Box sx={{ textAlign: 'center' }}>{pairing && <QrCode rows={pairing.rows} label={t('settings.remote.add')} />}</Box>
            </DialogContent>
            <DialogActions>
              {/* For MD-R on another Mac */}
              <Button sx={{ mr: 'auto' }} onClick={() => { if (pairing) void writeText(pairing.text).catch((e) => setError(String(e))); }}>{t('settings.remote.copyCode')}</Button>
              <Button onClick={() => void run(cancelRemotePairing)}>{t('buttons.cancel')}</Button>
            </DialogActions>
          </>
        )}
      </Dialog>

      <Dialog open={!!allowing} onClose={() => setAllowing(null)}>
        <DialogTitle>{t('settings.remote.mayTypeTitle', { name: allowing?.name })}</DialogTitle>
        <DialogContent>{t('settings.remote.mayTypeDescription')}</DialogContent>
        <DialogActions>
          <Button autoFocus onClick={() => setAllowing(null)}>{t('buttons.cancel')}</Button>
          <Button
            onClick={() => {
              const key = allowing?.key;
              setAllowing(null);
              if (key) void run(() => allowRemoteTyping(key, true));
            }}
          >
            {t('settings.remote.allow')}
          </Button>
        </DialogActions>
      </Dialog>

      <Dialog open={!!removing} onClose={() => setRemoving(null)}>
        <DialogTitle>{t('settings.remote.removeTitle', { name: removing?.name })}</DialogTitle>
        <DialogContent>{t('settings.remote.removeDescription')}</DialogContent>
        <DialogActions>
          <Button autoFocus onClick={() => setRemoving(null)}>{t('buttons.cancel')}</Button>
          <Button
            color="error"
            onClick={() => {
              const key = removing?.key;
              setRemoving(null);
              if (key) void run(() => revokeRemotePhone(key));
            }}
          >
            {t('settings.remote.remove')}
          </Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
};

export default RemoteTab;
