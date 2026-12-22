import { useEffect, useRef, useState } from 'react'
import { useI18n } from '@/i18n'
import { Download, Mic } from '@/ui/pixel-icons'
import { errorText } from '@/lib/bridge'
import { audioDevices, chooseInput, chooseOutput, testMicrophone, type AudioDevice, type AudioDevices } from '@/lib/calls'
import { chatExportHistory, chatSettingsGet, chatSettingsSet, here, useChatStatus, type ChatSettings } from '@/lib/chat'
import { Button, Check as Toggle, Dropdown, Modal, Section, Segmented } from '@/ui'
import { PixelBar } from '@/ui/pixel-scene'
import { ChatSetup } from './ChatSetup'

/** "The system's" device, as a choice in the lists. */
const SYSTEM = '__system__'

/**
 * Everything about chat and calls in one place: chat on this device (keys,
 * backup, devices), how messages behave, what notifications show, the
 * microphone and speaker calls use, and your history. The same panel in
 * Kryoto Desktop's Settings and behind the friends list's gear.
 */
export function ChatSettingsPanel({ available, calls }: { available: boolean; calls: boolean }) {
  const { t } = useI18n()
  const status = useChatStatus()
  const online = status?.state === 'online'
  const [settings, setSettings] = useState<ChatSettings | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [exported, setExported] = useState<string | null>(null)

  useEffect(() => {
    if (!online) return
    let alive = true
    void chatSettingsGet()
      .then((s) => alive && setSettings(s))
      .catch((e) => alive && setError(errorText(e)))
    return () => {
      alive = false
    }
  }, [online])

  const save = (next: ChatSettings) => {
    setSettings(next)
    void chatSettingsSet(next).catch((e) => setError(errorText(e)))
  }

  return (
    <div className="grid gap-7">
      {/* The card names itself ("Chat on this PC"). */}
      <ChatSetup available={available} />

      {online && settings ? (
        <Section title={t('chat.settings.messages')} anchor="messages">
          <Toggle checked={settings.readReceipts} onChange={(v) => save({ ...settings, readReceipts: v })} label={t('chat.settings.readReceipts')} />
          <Toggle checked={settings.typing} onChange={(v) => save({ ...settings, typing: v })} label={t('chat.settings.typing')} />
          <Toggle checked={settings.gifsAuto} onChange={(v) => save({ ...settings, gifsAuto: v })} label={t('chat.settings.gifsAuto')} />
        </Section>
      ) : null}

      {online && settings ? (
        <Section title={t('chat.settings.notificationsShow')} anchor="notifications-show">
          <Segmented
            value={settings.notificationContent}
            onChange={(v) => save({ ...settings, notificationContent: v })}
            options={[
              { value: 'name', label: t('chat.settings.notifyName') },
              { value: 'full', label: t('chat.settings.notifyFull') },
              { value: 'none', label: t('chat.settings.notifyNone') },
            ]}
          />
        </Section>
      ) : null}

      {calls ? <CallDevices /> : null}

      {online ? (
        <Section title={t('chat.settings.yourMessages')} anchor="your-messages" hint={t('chat.settings.yourMessagesHint', { place: here() })}>
          <div className="flex flex-wrap items-center gap-3">
            <Button
              size="sm"
              onClick={() =>
                void chatExportHistory()
                  .then((where) => setExported(where ? t('chat.settings.savedTo', { path: where }) : null))
                  .catch((e) => setError(errorText(e)))
              }
            >
              <Download className="size-3" aria-hidden />
              {t('chat.settings.exportHistory')}
            </Button>
            {exported ? <span className="text-[11px] text-muted-foreground">{exported}</span> : null}
          </div>
        </Section>
      ) : null}

      {error ? <p className="text-xs text-destructive">{error}</p> : null}
    </div>
  )
}

function choices(list: AudioDevice[], t: ReturnType<typeof useI18n>['t']): { value: string; label: string }[] {
  return [{ value: SYSTEM, label: t('chat.settings.sameAsSystem') }, ...list.map((x) => ({ value: x.id, label: x.label }))]
}

function chosen(list: AudioDevice[], id: string | null): string {
  return id && list.some((x) => x.id === id) ? id : SYSTEM
}

/** The microphone and speaker calls use, and a microphone test with its level. */
function CallDevices() {
  const { t } = useI18n()
  const [d, setD] = useState<AudioDevices | null>(null)
  const [testing, setTesting] = useState(false)
  const [level, setLevel] = useState(0)
  const [error, setError] = useState<string | null>(null)
  const stop = useRef<(() => void) | null>(null)

  const load = () => void audioDevices().then(setD).catch(() => setD(null))
  useEffect(() => {
    load()
    navigator.mediaDevices?.addEventListener?.('devicechange', load)
    return () => {
      navigator.mediaDevices?.removeEventListener?.('devicechange', load)
      stop.current?.()
    }
  }, [])

  const toggleTest = async () => {
    setError(null)
    if (stop.current) {
      stop.current()
      stop.current = null
      setTesting(false)
      setLevel(0)
      return
    }
    try {
      stop.current = await testMicrophone(setLevel)
      setTesting(true)
      // Names appear once the microphone has been allowed.
      load()
    } catch (e) {
      setError(errorText(e))
    }
  }

  const restartTest = async () => {
    if (!stop.current) return
    stop.current()
    stop.current = await testMicrophone(setLevel).catch(() => null)
  }

  if (!d) return null
  const unnamed = d.inputs.length > 0 && d.inputs.every((x) => /^Microphone \d+$/.test(x.label))
  return (
    <Section title={t('chat.settings.calls')} anchor="calls" hint={t('chat.settings.callsHint')}>
      <div className="grid gap-1.5">
        <span className="text-xs text-foreground">{t('chat.settings.microphone')}</span>
        <Dropdown
          label={t('chat.settings.microphone')}
          value={chosen(d.inputs, d.input)}
          options={choices(d.inputs, t)}
          onChange={(v) =>
            void chooseInput(v === SYSTEM ? null : v)
              .then(() => audioDevices().then(setD))
              .then(restartTest)
              .catch((e) => setError(errorText(e)))
          }
        />
        {unnamed ? <span className="text-[11px] text-muted-foreground">{t('chat.settings.testToName')}</span> : null}
      </div>
      <div className="flex flex-wrap items-center gap-3">
        <Button size="sm" onClick={() => toggleTest()} aria-pressed={testing}>
          <Mic className="size-3" aria-hidden />
          {testing ? t('chat.settings.stopTest') : t('chat.settings.testMicrophone')}
        </Button>
        {testing ? (
          <span className="text-[11px] leading-none text-muted-foreground" aria-label={level > 0.08 ? t('chat.settings.hearingYou') : t('chat.settings.quiet')}>
            <PixelBar at={level} cells={24} quick />
          </span>
        ) : null}
      </div>
      {d.canPickOutput ? (
        <div className="grid gap-1.5">
          <span className="text-xs text-foreground">{t('chat.settings.speaker')}</span>
          <Dropdown
            label={t('chat.settings.speaker')}
            value={chosen(d.outputs, d.output)}
            options={choices(d.outputs, t)}
            onChange={(v) =>
              void chooseOutput(v === SYSTEM ? null : v)
                .then(() => audioDevices().then(setD))
                .catch((e) => setError(errorText(e)))
            }
          />
        </div>
      ) : null}
      {error ? <p className="text-xs text-destructive">{error}</p> : null}
    </Section>
  )
}

/** The same panel as a dialog, for the friends list's gear. */
export function ChatSettingsDialog({ available, calls, onClose }: { available: boolean; calls: boolean; onClose: () => void }) {
  const { t } = useI18n()
  return (
    <Modal title={t('chat.settings.title')} onClose={onClose}>
      <ChatSettingsPanel available={available} calls={calls} />
    </Modal>
  )
}
