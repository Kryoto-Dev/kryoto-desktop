import { ProfileLink, TeamName } from '@/ui/TeamName'
import { Face } from '@/ui/Face'
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useI18n } from '@/i18n'
import {
  AlertCircle,
  ArrowLeft,
  Check,
  CheckCheck,
  Clock,
  Copy,
  Gamepad2,
  ImagePlay,
  Paperclip,
  Phone,
  PhoneMissed,
  Download,
  Flag,
  Lock,
  Pencil,
  Reply,
  Send,
  Settings2,
  ShieldAlert,
  ShieldCheck,
  Shield,
  SmilePlus,
  Trash2,
  Users,
  X,
} from '@/ui/pixel-icons'
import { errorText, on } from '@/lib/bridge'
import {
  chatDelete,
  chatEdit,
  chatGifSearch,
  chatIdentityAck,
  chatMarkRead,
  chatMessages,
  chatReact,
  chatSend,
  chatSendGif,
  chatSettingsGet,
  chatTyping,
  chatVerifyInfo,
  chatVerifyMark,
  parseGif,
  parseInvite,
  parseFile,
  parseCall,
  callLine,
  chatSendFile,
  chatFileSave,
  chatFilePreview,
  type FileInfo,
  QUICK_REACTIONS,
  chatReactionEmoji,
  chatReactionFor,
  textLimit,
  type ChatMessage,
  type ChatSettings,
  type Gif,
  type GroupView,
  type Invite,
  type VerifyInfo,
  groupConversationId,
} from '@/lib/chat'
import type { Friend } from '@/hooks/useFriends'
import { InvitePicker, type InviteGame } from './InvitePicker'
import { ChatSettingsDialog } from './ChatSettings'
import { ReportDialog } from './ReportDialog'
import { startCall } from '@/lib/calls'
import { Button, Caption, ContextMenu, IconButton, Modal, type MenuEntry } from '@/ui'
import { cn } from '@/lib/utils'
import { artSrc, artTint } from '@/lib/art'
import { adultBlur, useShowAdult } from '@/lib/adult'
import { Picture, TitleCard } from '@/ui/Picture'
import { PictureThumb, PictureViewer } from '@/ui/PictureViewer'
import { ArtLoading } from '@/library/Art'
import { call } from '@/lib/bridge'
import { RichText } from '@/rich/RichText'
import { EmojiGlyph } from '@/rich/EmojiGlyph'
import { EmojiButton, RichTextarea, editableMentions, storedMentions, withShortcodes, type MentionCandidate } from '@/rich/RichEditor'
import { plainRich } from '@/rich/rich-text'
import { mediaRatio, singleMediaWidth } from '@/rich/attachment-layout'
import { jumpToMessage, messageAnchor } from '@/rich/jump'
import type { MentionIdentity } from '@/rich/mentions'

const EDIT_WINDOW_MS = 24 * 60 * 60 * 1000
const TYPING_REPEAT_MS = 4000

/** The 1:1 conversation id, as km-core builds it: "dm:" + both ids, smaller first. */
export function dmConversationId(a: string, b: string): string {
  const [lo, hi] = BigInt(a) <= BigInt(b) ? [BigInt(a), BigInt(b)] : [BigInt(b), BigInt(a)]
  const hex = (n: bigint) => n.toString(16).padStart(16, '0')
  return `646d3a${hex(lo)}${hex(hi)}`
}

function time(ms: number): string {
  return new Date(ms).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })
}

/** The divider over a new day's messages: Today, Yesterday, or the date. */
function dayLabel(ms: number, t: ReturnType<typeof useI18n>['t']): string {
  const d = new Date(ms)
  const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime()
  const days = Math.round((start(new Date()) - start(d)) / 86_400_000)
  if (days === 0) return t('chat.pane.today')
  if (days === 1) return t('chat.pane.yesterday')
  return d.toLocaleDateString(undefined, { weekday: days < 7 ? 'long' : undefined, day: 'numeric', month: 'long', year: d.getFullYear() === new Date().getFullYear() ? undefined : 'numeric' })
}

function StatusIcon({ status }: { status: ChatMessage['status'] }) {
  const { t } = useI18n()
  const cls = 'size-3'
  switch (status) {
    case 'sending':
      return <Clock className={cls} aria-label={t('chat.status.sending')} />
    case 'sent':
      return <Check className={cls} aria-label={t('chat.status.sent')} />
    case 'delivered':
      return <CheckCheck className={cls} aria-label={t('chat.status.delivered')} />
    case 'read':
      return <CheckCheck className={cn(cls, 'text-primary')} aria-label={t('chat.status.read')} />
    case 'failed':
      return <AlertCircle className={cn(cls, 'text-destructive')} aria-label={t('chat.status.notSent')} />
    default:
      return null
  }
}

function GifView({ gif, auto }: { gif: Gif; auto: boolean }) {
  const { t } = useI18n()
  const [load, setLoad] = useState(auto)
  const [open, setOpen] = useState(false)
  const w = Math.min(gif.width || 240, 260)
  const h = gif.width ? Math.round((gif.height / gif.width) * w) : 180
  if (!load) {
    return (
      <button
        type="button"
        onClick={() => setLoad(true)}
        className="kryo-radius grid place-items-center border border-dashed border-border text-[11px] text-muted-foreground"
        style={{ width: w, height: h }}
        title={t('chat.gif.loadTitle')}
      >
        {t('chat.gif.placeholder', { title: gif.title || t('chat.gif.tapToLoad') })}
      </button>
    )
  }
  const src = artSrc(gif.url)
  const name = gif.title || 'GIF'
  return (
    <>
      <PictureThumb
        src={src}
        label={t('chat.file.open', { name })}
        onOpen={() => setOpen(true)}
        style={{ width: `min(${w}px, 62vw)`, aspectRatio: `${w} / ${h}` }}
        className="kryo-radius bg-secondary"
        imgClassName="object-contain"
      />
      {open && src ? <PictureViewer pictures={[{ src, preview: src, alt: name, width: gif.width, height: gif.height }]} index={0} onClose={() => setOpen(false)} /> : null}
    </>
  )
}

/** A picture in a chat bubble is held to this, whole and at its own shape. */
const BUBBLE_LIMITS = { width: 420, height: 320 }

function size(n: number): string {
  if (n < 1000) return `${n} B`
  if (n < 1000 * 1000) return `${(n / 1000).toFixed(0)} KB`
  return `${(n / 1000 / 1000).toFixed(1)} MB`
}

/** A file in a message: images show inline (decrypted here), anything can be saved. */
function FileCard({ msgId, file }: { msgId: string; file: FileInfo }) {
  const { t } = useI18n()
  const image = file.mime.startsWith('image/') && file.size <= 10 * 1024 * 1024
  const [src, setSrc] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [saved, setSaved] = useState(false)
  const [open, setOpen] = useState(false)
  // Older messages carry no size: they take their shape once the picture is here.
  const [learnt, setLearnt] = useState<{ width: number; height: number } | null>(null)
  const shape = file.width ? file : (learnt ?? file)
  useEffect(() => {
    if (!image) return
    let alive = true
    void chatFilePreview(msgId)
      .then((s) => {
        if (!alive) {
          if (s.startsWith('blob:')) URL.revokeObjectURL(s)
          return
        }
        setSrc(s)
        // Older messages carry no size: learn it from the picture itself.
        if (file.width) return
        const probe = new Image()
        probe.onload = () => alive && setLearnt({ width: probe.naturalWidth, height: probe.naturalHeight })
        probe.src = s
      })
      .catch((e) => alive && setError(errorText(e)))
    return () => {
      alive = false
      setSrc((current) => {
        if (current?.startsWith('blob:')) URL.revokeObjectURL(current)
        return current
      })
    }
  }, [msgId, image, file.width])
  const save = (
    <Button
      size="sm"
      onClick={() =>
        void chatFileSave(msgId)
          .then((w) => w && setSaved(true))
          .catch((e) => setError(errorText(e)))
      }
    >
      <Download className="size-3" aria-hidden /> {t('chat.file.save')}
    </Button>
  )
  // A bubble sizes itself to its content, so a percentage cannot hold this in on a phone.
  const room = { width: `min(${singleMediaWidth(shape, BUBBLE_LIMITS)}px, 62vw)`, aspectRatio: String(mediaRatio(shape)) }
  return (
    <span className="grid gap-2">
      {/* Decrypting first, then the picture: one loading box throughout; a picture that will not draw says so in its own place. */}
      {!image || (error && !src) ? null : src ? (
        <PictureThumb
          src={src}
          label={t('chat.file.open', { name: file.name })}
          onOpen={() => setOpen(true)}
          retry={false}
          fallback={<span>{t('chat.file.didNotLoad')}</span>}
          style={room}
          className="kryo-media-cell"
          imgClassName="object-contain"
        />
      ) : (
        <span className="kryo-media-cell" style={room}>
          <ArtLoading className="size-full" />
        </span>
      )}
      {src && open ? (
        <PictureViewer
          pictures={[{ src, alt: file.name, width: shape.width, height: shape.height }]}
          index={0}
          onClose={() => setOpen(false)}
          footer={
            <>
              <span className="mr-auto min-w-0 truncate text-[11px] text-muted-foreground">{error ?? (saved ? t('chat.file.sizeSaved', { size: size(file.size) }) : size(file.size))}</span>
              {save}
            </>
          }
        />
      ) : null}
      <span className="flex items-center gap-3">
        <span className="grid min-w-0">
          <b className="truncate text-xs">{file.name}</b>
          <span className="text-[10px] text-muted-foreground">{saved ? t('chat.file.sizeSaved', { size: size(file.size) }) : size(file.size)}</span>
        </span>
        {save}
      </span>
      {error ? <span className="text-[11px] text-destructive">{error}</span> : null}
    </span>
  )
}

function InviteCard({
  invite,
  outgoing,
  name,
  game,
  onJoin,
}: {
  invite: Invite
  outgoing: boolean
  name: string
  /** The invited game in your library, when you have it: its cover and adult flag. */
  game: InviteGame | undefined
  onJoin?: (invite: Invite) => void
}) {
  const { t } = useI18n()
  const showAdult = useShowAdult()
  const expired = invite.expiresAt > 0 && Date.now() > invite.expiresAt
  return (
    <span className="grid min-w-52 gap-2">
      <span className="flex items-center gap-3">
        {/* The invite carries no adult flag: a game not in your library has no cover here, and one that is follows the library's flag. */}
        <Picture
          src={artSrc(game?.cover)}
          tint={artTint([game?.cover])}
          blur={adultBlur(game?.nsfw ?? true, showAdult)}
          cells={false}
          className="kryo-radius h-14 w-10 shrink-0"
          // No cover: the game's title set in the box, never an empty one.
          fallback={
            <TitleCard title={invite.title} />
          }
        />
        <span className="grid min-w-0">
          <span className="text-[10px] uppercase tracking-wider text-muted-foreground">
            {outgoing ? t('chat.invite.youInvited', { name }) : t('chat.invite.invitesYou')}
          </span>
          <b className="truncate text-sm">{invite.title}</b>
          {invite.steamLobby ? <span className="text-[10px] text-muted-foreground">{t('chat.invite.lobby')}</span> : null}
        </span>
      </span>
      {outgoing ? null : expired ? (
        <span className="text-[11px] text-muted-foreground">{t('chat.invite.expired')}</span>
      ) : (
        <Button variant="primary" size="sm" onClick={() => onJoin?.(invite)}>
          {t('chat.invite.join')}
        </Button>
      )}
    </span>
  )
}

/**
 * One end-to-end encrypted conversation. Everything shown here came out of
 * the Rust engine as plaintext; keys never reach this view.
 */
export function ChatPane({
  peer,
  myId,
  meSupporter,
  meRank = meSupporter ? 'supporter' : null,
  onProfile,
  request,
  onRespond,
  games = [],
  onJoinInvite,
  group,
  nameOf = () => 'Someone',
  usernameOf = () => null,
  onMembers,
  canCall = false,
  face,
  onBack,
}: {
  peer: { id: string; name: string; supporter: boolean; rank?: string | null }
  /** Their picture and what they are doing, for the header (people, not groups). */
  face?: Pick<Friend, 'username' | 'avatarUrl' | 'online' | 'playing'>
  /** Back to the list, where the list and the conversation take turns. */
  onBack?: () => void
  myId: string
  meSupporter: boolean
  /** Your donation rank: which rank emoji and stickers you are offered and yours draw as. */
  meRank?: string | null
  onProfile: () => void
  /**
   * Not a friend: `incoming` is their message request waiting for your
   * answer, `outgoing` yours waiting for theirs.
   */
  request?: 'incoming' | 'outgoing'
  onRespond?: (accept: boolean) => Promise<void>
  /** Library games to invite to, and what "Join" on an invite does. */
  games?: InviteGame[]
  onJoinInvite?: (invite: Invite) => void
  /** A group chat: `peer.id` is then "g:<id>" and `peer.name` the group's name. */
  group?: GroupView
  /** Names of the people writing in a group. */
  nameOf?: (userId: string) => string
  usernameOf?: (userId: string) => string | null
  onMembers?: () => void
  /** Voice calls are rolled out to this account. */
  canCall?: boolean
}) {
  const { t } = useI18n()
  const conversationId = useMemo(() => (group ? groupConversationId(group.id) : dmConversationId(myId, peer.id)), [group, myId, peer.id])
  // Who can be @mentioned here: the person, or the group's members. Their names
  // come from kryo.to's chat people (anonymous accounts are never among them).
  const known = useMemo<MentionCandidate[]>(() => {
    const ids = group ? group.members.map((x) => x.userId).filter((id) => id !== myId) : [peer.id]
    return ids.flatMap((id) => {
      const username = group ? usernameOf(id) : (face?.username ?? usernameOf(id))
      if (!username) return []
      return [{ id, username, displayName: group ? nameOf(id) : peer.name, avatarUrl: !group ? (face?.avatarUrl ?? null) : null }]
    })
  }, [group, myId, peer.id, peer.name, face?.username, face?.avatarUrl, usernameOf, nameOf])
  const findPeople = useCallback(
    (q: string) => {
      const term = q.toLowerCase()
      return known.filter((p) => !term || p.username.toLowerCase().includes(term) || (p.displayName ?? '').toLowerCase().includes(term))
    },
    [known],
  )
  const identityOf = useCallback(
    (id: string): MentionIdentity | null => {
      const p = known.find((x) => x.id === id)
      return p ? { state: 'user', id, username: p.username, displayName: p.displayName } : null
    },
    [known],
  )
  const [messages, setMessages] = useState<ChatMessage[]>([])
  const [shown, setShown] = useState(80)
  const sending = useRef(false)
  const [busySend, setBusySend] = useState(false)
  const [text, setText] = useState('')
  const [replyTo, setReplyTo] = useState<ChatMessage | null>(null)
  const [editing, setEditing] = useState<ChatMessage | null>(null)
  const [deleting, setDeleting] = useState<ChatMessage | null>(null)
  const [reactingTo, setReactingTo] = useState<string | null>(null)
  const [typing, setTyping] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [settings, setSettings] = useState<ChatSettings | null>(null)
  const [settingsOpen, setSettingsOpen] = useState(false)
  const [gifOpen, setGifOpen] = useState(false)
  const [answering, setAnswering] = useState(false)
  const [verify, setVerify] = useState<VerifyInfo | null>(null)
  const [verifyOpen, setVerifyOpen] = useState(false)
  const [inviting, setInviting] = useState(false)
  const [reporting, setReporting] = useState<string | null>(null)
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuEntry[] } | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  // Right-click on a message: what its hover buttons do, and copying it.
  const messageMenu = (m: ChatMessage, canChange: boolean): MenuEntry[] => [
    { label: t('chat.pane.reply'), icon: <Reply />, onSelect: () => setReplyTo(m) },
    { label: t('chat.pane.react'), icon: <SmilePlus />, onSelect: () => setReactingTo(m.msgId) },
    ...(m.kind === 'text' ? [{ label: t('chat.pane.copyText'), icon: <Copy />, onSelect: () => void navigator.clipboard?.writeText(editableMentions(m.body, known)).catch(() => {}) }] : []),
    ...(canChange && m.kind === 'text'
      ? [{ label: t('chat.pane.edit'), icon: <Pencil />, onSelect: () => {
          setEditing(m)
          setReplyTo(null)
          setText(editableMentions(m.body, known))
        } }]
      : []),
    ...(canChange || !m.outgoing ? [{ separator: true } as const] : []),
    ...(canChange ? [{ label: t('chat.pane.deleteForEveryone'), icon: <Trash2 />, danger: true, onSelect: () => setDeleting(m) }] : []),
    ...(!m.outgoing ? [{ label: t('chat.pane.report'), icon: <Flag />, danger: true, onSelect: () => setReporting(m.msgId) }] : []),
  ]
  const waiting = request === 'incoming'
  const bottom = useRef<HTMLDivElement>(null)
  const box = useRef<HTMLTextAreaElement>(null)
  const typingSent = useRef(0)
  const typingStop = useRef<number | undefined>(undefined)
  const limit = textLimit(meSupporter)

  const markRead = useCallback(() => {
    if (document.hasFocus()) void chatMarkRead(peer.id).catch(() => {})
  }, [peer.id])

  // Their security key: verified or not, and whether it just changed.
  const loadVerify = useCallback(() => {
    // In a group each member is verified in your one-to-one chat with them.
    if (group) return
    void chatVerifyInfo(peer.id).then(setVerify).catch(() => {})
  }, [peer.id, group])
  useEffect(() => {
    setVerify(null)
    loadVerify()
    const stop = on<{ userId: string }>('chat-identity-changed', (e) => e.userId === peer.id && loadVerify())
    return () => void stop.then((f) => f())
  }, [peer.id, loadVerify])
  const keyChanged = verify?.pendingChange ?? false

  // Load, and follow along.
  useEffect(() => {
    let alive = true
    setMessages([])
    setShown(80)
    setReplyTo(null)
    setEditing(null)
    setTyping(false)
    void chatMessages(peer.id)
      .then((m) => {
        if (!alive) return
        setMessages(m)
        markRead()
      })
      .catch((e) => alive && setError(errorText(e)))
    void chatSettingsGet().then((s) => alive && setSettings(s)).catch(() => {})
    let typingTimer: number | undefined
    const stops = [
      on<ChatMessage>('chat-message', (m) => {
        if (m.conversationId !== conversationId) return
        setMessages((list) => (list.some((x) => x.msgId === m.msgId) ? list : [...list, m]))
        if (!m.outgoing) {
          setTyping(false)
          markRead()
        }
      }),
      on<ChatMessage>('chat-updated', (m) => {
        if (m.conversationId !== conversationId) return
        setMessages((list) => list.map((x) => (x.msgId === m.msgId ? m : x)))
      }),
      // Past messages from another of this account's devices (KB-0254).
      on<{ conversations: string[] }>('chat-history-merged', (h) => {
        if (!h.conversations.includes(conversationId)) return
        void chatMessages(peer.id).then((m) => alive && setMessages(m)).catch(() => {})
      }),
      on<{ conversationId: string; active: boolean }>('chat-typing', (t) => {
        if (t.conversationId !== conversationId) return
        setTyping(t.active)
        window.clearTimeout(typingTimer)
        if (t.active) typingTimer = window.setTimeout(() => setTyping(false), 6000)
      }),
    ]
    const onFocus = () => markRead()
    window.addEventListener('focus', onFocus)
    return () => {
      alive = false
      window.clearTimeout(typingTimer)
      window.removeEventListener('focus', onFocus)
      stops.forEach((p) => void p.then((f) => f()))
    }
  }, [peer.id, conversationId, markRead])

  useEffect(() => {
    bottom.current?.scrollIntoView({ block: 'end' })
  }, [messages.length, typing])

  // Starting a reply or an edit puts you in the message box, at the end.
  useEffect(() => {
    if (!replyTo && !editing) return
    const el = box.current
    if (!el) return
    el.focus()
    el.setSelectionRange(el.value.length, el.value.length)
  }, [replyTo, editing])

  const stopTyping = useCallback(() => {
    if (typingSent.current) {
      typingSent.current = 0
      void chatTyping(peer.id, false).catch(() => {})
    }
  }, [peer.id])

  const onType = (value: string) => {
    setText(value)
    if (editing) return
    const now = Date.now()
    if (value.trim() && now - typingSent.current > TYPING_REPEAT_MS) {
      typingSent.current = now
      void chatTyping(peer.id, true).catch(() => {})
    }
    window.clearTimeout(typingStop.current)
    typingStop.current = window.setTimeout(stopTyping, TYPING_REPEAT_MS)
  }

  /** What a message said, as one line for a quote. */
  const quoteLine = (q: ChatMessage): string =>
    q.kind === 'gif'
      ? 'GIF'
      : q.kind === 'file'
        ? t('chat.pane.quoteFile', { name: parseFile(q.body)?.name ?? '' })
        : q.kind === 'invite'
          ? t('chat.pane.quoteInvite', { title: parseInvite(q.body)?.title ?? '' })
          : plainRich(editableMentions(q.body, known)).replace(/\s+/g, ' ').slice(0, 120)

  /**
   * The server never reads an encrypted message, so this app tells kryo.to
   * who it mentions (the ids and the message id, nothing said) and kryo.to
   * notifies them, once per message.
   */
  const tellMentioned = (ids: string[], msgId: string) => {
    if (ids.length) void call('chat_mention_notify', { ids, message: msgId, group: Boolean(group) }).catch(() => {})
  }

  const submit = async () => {
    if (sending.current) return
    sending.current = true
    setBusySend(true)
    try {
      const value = await withShortcodes(text.trim())
      if (!value || value.length > limit) return
      setError(null)
      window.clearTimeout(typingStop.current)
      stopTyping()
      // `@username` of people in this chat travels as their id (rich/mentions.ts).
      const stored = storedMentions(value, known)
      try {
        if (editing) {
          const m = await chatEdit(editing.msgId, stored.text)
          setMessages((list) => list.map((x) => (x.msgId === m.msgId ? m : x)))
          setEditing(null)
          tellMentioned(stored.ids, m.msgId)
        } else {
          const m = await chatSend(peer.id, stored.text, replyTo?.msgId)
          setMessages((list) => (list.some((x) => x.msgId === m.msgId) ? list.map((x) => (x.msgId === m.msgId ? m : x)) : [...list, m]))
          setReplyTo(null)
          tellMentioned(stored.ids, m.msgId)
        }
        setText('')
      } catch (e) {
        setError(errorText(e))
      }
    } finally {
      sending.current = false
      setBusySend(false)
    }
  }

  /** A sticker is a message of its own, sent as soon as it is picked. */
  const sendSticker = async (token: string) => {
    setError(null)
    try {
      const m = await chatSend(peer.id, token, replyTo?.msgId)
      setMessages((list) => (list.some((x) => x.msgId === m.msgId) ? list : [...list, m]))
      setReplyTo(null)
    } catch (e) {
      setError(errorText(e))
    }
  }

  const toggleReaction = (m: ChatMessage, emoji: string) => {
    const mine = m.reactions.find((r) => r.emoji === emoji)?.userIds.includes(myId) ?? false
    setReactingTo(null)
    void chatReact(m.msgId, emoji, mine).catch((e) => setError(errorText(e)))
  }


  const byId = useMemo(() => new Map(messages.map((m) => [m.msgId, m])), [messages])
  const parsed = useMemo(() => {
    const map = new Map<string, { gif: ReturnType<typeof parseGif>; invite: ReturnType<typeof parseInvite>; file: ReturnType<typeof parseFile> }>()
    for (const m of messages) {
      map.set(m.msgId, {
        gif: m.kind === 'gif' && !m.deleted ? parseGif(m.body) : null,
        invite: m.kind === 'invite' && !m.deleted ? parseInvite(m.body) : null,
        file: m.kind === 'file' && !m.deleted ? parseFile(m.body) : null,
      })
    }
    return map
  }, [messages])
  const counter = limit - text.length

  return (
    <section className="grid h-full min-h-0 min-w-0 grid-rows-[auto_minmax(0,1fr)_auto] overflow-hidden">
      <header className={cn('flex items-center justify-between gap-3 border-b border-border py-3', onBack ? 'px-3' : 'px-5')}>
        <div className="flex min-w-0 items-center gap-3">
          {onBack ? (
            <IconButton label={t('chat.pane.back')} onClick={onBack}>
              <ArrowLeft className="size-4" />
            </IconButton>
          ) : null}
          {group ? (
            <span className="kryo-pill grid size-8 shrink-0 place-items-center bg-secondary">
              <Users className="size-4 text-muted-foreground" aria-hidden />
            </span>
          ) : (
            <button type="button" onClick={onProfile} className="kryo-pill relative shrink-0" title={t('chat.pane.profileOf', { name: peer.name })} aria-label={t('chat.pane.profileOf', { name: peer.name })}>
              <Face url={face?.avatarUrl ?? null} name={peer.name} className="size-8 text-xs" />
              {face?.playing || face?.online ? (
                <span className={cn('k-presence absolute -bottom-0.5 -right-0.5 size-2.5 rounded-full border-2 border-background', face.playing ? 'bg-primary' : 'bg-success')} aria-hidden />
              ) : null}
            </button>
          )}
          <div className="grid min-w-0">
            <ProfileLink username={group ? null : face?.username} onProfile={onProfile} className="truncate text-sm font-bold text-foreground hover:underline focus-visible:outline-2 focus-visible:outline-primary"><TeamName username={group ? null : face?.username}>{peer.name}</TeamName></ProfileLink>
            <span className="flex min-w-0 items-center gap-1 text-[10px] uppercase tracking-wider text-muted-foreground">
              {face?.playing ? (
                <span className="truncate normal-case tracking-normal text-foreground/80">{t('chat.pane.playing', { title: face.playing.title })}</span>
              ) : (
                <>
                  <Lock className="size-3 shrink-0" aria-hidden />
                  <span className="truncate">{group ? t('chat.pane.groupEncrypted', { count: String(group.members.length) }) : t('chat.pane.encrypted')}</span>
                </>
              )}
            </span>
          </div>
        </div>
        <div className="flex gap-1">
          {group ? (
            <IconButton label={t('chat.pane.members', { count: String(group.members.length) })} onClick={() => onMembers?.()}>
              <Users className="size-4" />
            </IconButton>
          ) : (
            <>
              {canCall && !request ? (
                <IconButton label={t('chat.pane.call', { name: peer.name })} onClick={() => void startCall(peer.id).catch((e) => setError(errorText(e)))}>
                  <Phone className="size-4" />
                </IconButton>
              ) : null}
              <IconButton label={verify?.verified ? t('chat.pane.isVerified', { name: peer.name }) : t('chat.pane.verify', { name: peer.name })} onClick={() => setVerifyOpen(true)}>
                {keyChanged ? (
                  <ShieldAlert className="size-4 text-destructive" />
                ) : verify?.verified ? (
                  <ShieldCheck className="size-4 text-success" />
                ) : (
                  <Shield className="size-4" />
                )}
              </IconButton>
            </>
          )}
          <IconButton label={t('chat.pane.settings')} onClick={() => setSettingsOpen(true)}>
            <Settings2 className="size-4" />
          </IconButton>
        </div>
      </header>

      <div className="grid min-h-0 grid-cols-[minmax(0,1fr)] content-start gap-2 overflow-auto px-5 py-4" aria-live="polite">
        {messages.length === 0 ? (
          <p className="py-10 text-center text-xs text-muted-foreground">
            {group ? t('chat.pane.emptyGroup') : t('chat.pane.empty', { name: peer.name })}
          </p>
        ) : null}
        {messages.length > shown ? (
          <button type="button" className="justify-self-center text-xs text-muted-foreground hover:text-foreground" onClick={() => setShown((n) => n + 80)}>
            Show earlier messages
          </button>
        ) : null}
        {(messages.length > shown ? messages.slice(-shown) : messages).map((m, i, visible) => {
          const earlier = messages.length - visible.length
          const newDay = i === 0 ? earlier === 0 || dayLabel(messages[earlier - 1]!.sentAt, t) !== dayLabel(m.sentAt, t) : dayLabel(visible[i - 1]!.sentAt, t) !== dayLabel(m.sentAt, t)
          const quoted = m.replyTo ? byId.get(m.replyTo) : null
          const gif = parsed.get(m.msgId)?.gif ?? null
          const invite = parsed.get(m.msgId)?.invite ?? null
          const file = parsed.get(m.msgId)?.file ?? null
          const canChange = m.outgoing && !m.deleted && Date.now() - m.sentAt < EDIT_WINDOW_MS
          return (
            <Fragment key={m.msgId}>
            {newDay ? (
              <div className="flex items-center gap-3 py-1 text-[10px] uppercase tracking-wider text-muted-foreground" role="separator" aria-label={dayLabel(m.sentAt, t)}>
                <span className="h-px grow bg-border" aria-hidden />
                {dayLabel(m.sentAt, t)}
                <span className="h-px grow bg-border" aria-hidden />
              </div>
            ) : null}
            {m.kind === 'call' ? (
              // A finished call: who called and how it went, between the messages.
              <div className="flex items-center justify-center gap-1.5 py-1 text-[11px] text-muted-foreground">
                {parseCall(m.body)?.answered ? <Phone className="size-3" aria-hidden /> : <PhoneMissed className="size-3 text-destructive" aria-hidden />}
                <span>{(() => { const c = parseCall(m.body); return c ? callLine(c, myId, peer.name) : t('chat.pane.callFallback') })()}</span>
                <span aria-hidden>·</span>
                <span>{time(m.sentAt)}</span>
              </div>
            ) : (
            <div
              id={messageAnchor(m.msgId)}
              className={cn('group flex', m.outgoing ? 'justify-end' : 'justify-start')}
              onContextMenu={(e) => {
                // A link or a picture keeps the system's own menu (open, save).
                if (m.deleted || waiting || (e.target as HTMLElement).closest('a,img,video')) return
                e.preventDefault()
                setMenu({ x: e.clientX, y: e.clientY, items: messageMenu(m, canChange) })
              }}
            >
              <div className={cn('grid max-w-[75%] gap-1', m.outgoing ? 'justify-items-end' : 'justify-items-start')}>
                {group && !m.outgoing ? <ProfileLink username={usernameOf(m.senderUser)} className="text-[10px] font-bold text-muted-foreground hover:underline focus-visible:outline-2 focus-visible:outline-primary"><TeamName username={usernameOf(m.senderUser)}>{nameOf(m.senderUser)}</TeamName></ProfileLink> : null}
                {quoted ? (
                  <span className="kryo-reply-quote max-w-full">
                    <Reply className="size-3 shrink-0" aria-hidden />
                    <span className="sr-only">{t('chat.pane.replyingToSr')}</span>
                    {quoted.deleted ? (
                      <span className="italic">{t('chat.pane.messageDeleted')}</span>
                    ) : (
                      <>
                        {quoted.outgoing ? (
                          <b className="shrink-0 text-foreground">{t('chat.pane.you')}</b>
                        ) : (
                          <ProfileLink username={group ? usernameOf(quoted.senderUser) : (face?.username ?? usernameOf(quoted.senderUser))} className="shrink-0 font-bold text-foreground hover:underline">
                            {group ? nameOf(quoted.senderUser) : peer.name}
                          </ProfileLink>
                        )}
                        <button type="button" onClick={() => jumpToMessage(quoted.msgId)} className="min-w-0 truncate text-left hover:text-foreground" aria-label={t('chat.pane.goToQuoted')}>
                          <RichText text={quoteLine(quoted)} effects={false} people={identityOf} />
                        </button>
                      </>
                    )}
                  </span>
                ) : m.replyTo ? (
                  <span className="kryo-reply-quote">
                    <Reply className="size-3 shrink-0" aria-hidden />
                    <span className="italic">{t('chat.pane.replyingToEarlier')}</span>
                  </span>
                ) : null}
                <div
                  className={cn(
                    'kryo-radius min-w-0 whitespace-pre-wrap [overflow-wrap:anywhere] px-3 py-2 text-sm',
                    m.outgoing ? 'bg-secondary text-foreground' : 'border border-border bg-card text-foreground',
                    m.deleted && 'italic text-muted-foreground',
                  )}
                >
                  {m.deleted ? (
                    t('chat.pane.messageDeleted')
                  ) : gif ? (
                    <GifView gif={gif} auto={settings?.gifsAuto ?? true} />
                  ) : file ? (
                    <FileCard msgId={m.msgId} file={file} />
                  ) : invite ? (
                    <InviteCard invite={invite} outgoing={m.outgoing} name={peer.name} game={games.find((g) => g.slug === invite.slug)} onJoin={onJoinInvite} />
                  ) : (
                    // Effects only from supporters: nobody's server can strip them from
                    // an encrypted message, so the sender's standing decides (as for GIFs).
                    <RichText
                      text={m.body}
                      effects={m.outgoing ? meSupporter : !group && peer.supporter}
                      rank={m.outgoing ? meRank : group ? null : peer.rank !== undefined ? peer.rank : peer.supporter ? 'supporter' : null}
                      people={identityOf}
                    />
                  )}
                </div>
                <span className="flex items-center gap-1.5 text-[10px] text-muted-foreground">
                  {time(m.sentAt)}
                  {m.editedAt && !m.deleted ? <span>{t('chat.pane.edited')}</span> : null}
                  {m.outgoing && !(group && ['sent', 'delivered', 'read'].includes(m.status)) ? <StatusIcon status={m.status} /> : null}
                </span>
                {m.reactions.length > 0 ? (
                  <span className="flex flex-wrap gap-2">
                    {m.reactions.map((r) => (
                      <button
                        key={r.emoji}
                        type="button"
                        onClick={() => toggleReaction(m, r.emoji)}
                        className={cn(
                          'kryo-pill inline-flex h-8 items-center gap-1 border px-2 text-xs tabular-nums',
                          r.userIds.includes(myId) ? 'border-primary bg-primary/15 text-foreground' : 'border-border text-muted-foreground',
                        )}
                        aria-label={`${chatReactionEmoji(r.emoji) ? `:${chatReactionEmoji(r.emoji)}:` : r.emoji} ${r.userIds.length}`}
                      >
                        <EmojiGlyph emoji={chatReactionEmoji(r.emoji) ?? r.emoji} size={20} />
                        {r.userIds.length > 1 ? r.userIds.length : null}
                      </button>
                    ))}
                  </span>
                ) : null}
                {!m.deleted && !waiting ? (
                  <span className="flex gap-0.5 opacity-0 transition-opacity focus-within:opacity-100 group-hover:opacity-100">
                    <IconButton label={t('chat.pane.reply')} className="size-6" onClick={() => setReplyTo(m)}>
                      <Reply className="size-3" />
                    </IconButton>
                    <IconButton label={t('chat.pane.react')} className="size-6" onClick={() => setReactingTo(reactingTo === m.msgId ? null : m.msgId)}>
                      <SmilePlus className="size-3" />
                    </IconButton>
                    {canChange && m.kind === 'text' ? (
                      <IconButton
                        label={t('chat.pane.edit')}
                        className="size-6"
                        onClick={() => {
                          setEditing(m)
                          setReplyTo(null)
                          setText(editableMentions(m.body, known))
                        }}
                      >
                        <Pencil className="size-3" />
                      </IconButton>
                    ) : null}
                    {canChange ? (
                      <IconButton label={t('chat.pane.deleteForEveryone')} className="size-6" onClick={() => setDeleting(m)}>
                        <Trash2 className="size-3" />
                      </IconButton>
                    ) : null}
                    {!m.outgoing ? (
                      <IconButton label={t('chat.pane.report')} className="size-6" onClick={() => setReporting(m.msgId)}>
                        <Flag className="size-3" />
                      </IconButton>
                    ) : null}
                  </span>
                ) : null}
                {reactingTo === m.msgId ? (
                  <span className="kryo-pill flex gap-1 border border-border bg-card px-2 py-1">
                    {QUICK_REACTIONS.map((e) => (
                      <button key={e} type="button" className="kryo-radius inline-flex size-8 items-center justify-center text-lg hover:bg-secondary" onClick={() => toggleReaction(m, e)} aria-label={t('chat.pane.reactWith', { emoji: e })}>
                        <span className="kryo-emoji-char">{e}</span>
                      </button>
                    ))}
                    {/* Everything else, from the same picker as the message box: ours travel as a short code (lib/chat.ts). */}
                    <EmojiButton standard stickers={false} rank={meRank} align="left" onPick={(token, kind) => toggleReaction(m, kind === 'char' ? token : chatReactionFor(token.slice(1, -1)))} />
                  </span>
                ) : null}
              </div>
            </div>
            )}
            </Fragment>
          )
        })}
        {typing ? <p className="text-[11px] text-muted-foreground">{group ? t('chat.pane.someoneTyping') : t('chat.pane.typing', { name: peer.name })}</p> : null}
        {notice ? <p className="text-center text-[11px] text-muted-foreground">{notice}</p> : null}
        <div ref={bottom} />
      </div>

      {waiting ? (
        <footer className="grid gap-3 border-t border-border px-5 py-4">
          {error ? <p className="text-xs text-destructive">{error}</p> : null}
          <div className="grid gap-1">
            <b className="text-sm text-foreground">{t('chat.pane.wantsToMessage', { name: peer.name })}</b>
            <p className="text-xs text-muted-foreground">
              {t('chat.pane.requestAbout')}
            </p>
          </div>
          <div className="flex gap-2">
            <Button
              variant="primary"
              size="sm"
              disabled={answering}
              onClick={() => {
                setAnswering(true)
                setError(null)
                void onRespond?.(true)
                  .catch((e) => setError(errorText(e)))
                  .finally(() => setAnswering(false))
              }}
            >
              {t('chat.pane.accept')}
            </Button>
            <Button
              size="sm"
              disabled={answering}
              onClick={() => {
                setAnswering(true)
                setError(null)
                void onRespond?.(false)
                  .catch((e) => setError(errorText(e)))
                  .finally(() => setAnswering(false))
              }}
            >
              {t('chat.pane.decline')}
            </Button>
          </div>
        </footer>
      ) : keyChanged ? (
        <footer className="grid gap-3 border-t border-destructive/60 bg-destructive/10 px-5 py-4">
          <div className="grid gap-1">
            <b className="flex items-center gap-2 text-sm text-foreground">
              <ShieldAlert className="size-4 text-destructive" aria-hidden /> {t('chat.pane.keyChanged', { name: peer.name })}
            </b>
            <p className="text-xs text-muted-foreground">
              {t('chat.pane.keyChangedAbout')}
            </p>
          </div>
          {error ? <p className="text-xs text-destructive">{error}</p> : null}
          <div className="flex gap-2">
            <Button
              variant="primary"
              size="sm"
              onClick={() =>
                void chatIdentityAck(peer.id)
                  .then(loadVerify)
                  .catch((e) => setError(errorText(e)))
              }
            >
              {t('chat.pane.understand')}
            </Button>
            <Button size="sm" onClick={() => setVerifyOpen(true)}>
              {t('chat.pane.aboutVerifying')}
            </Button>
          </div>
        </footer>
      ) : (
      <footer className="grid gap-2 border-t border-border px-5 py-3">
        {error ? <p className="text-xs text-destructive">{error}</p> : null}
        {request === 'outgoing' ? (
          <p className="text-[11px] text-muted-foreground">
            {t('chat.pane.requestSent', { name: peer.name })}
          </p>
        ) : null}
        {replyTo || editing ? (
          <div className="flex items-center justify-between gap-2 text-[11px] text-muted-foreground">
            <span className="truncate">
              {editing ? t('chat.pane.editing') : replyTo?.outgoing ? t('chat.pane.replyingToYourself', { quote: replyTo ? quoteLine(replyTo) : '' }) : t('chat.pane.replyingTo', { name: group ? nameOf(replyTo?.senderUser ?? '') : peer.name, quote: replyTo ? quoteLine(replyTo) : '' })}
            </span>
            <IconButton
              label={t('chat.pane.cancel')}
              className="size-6"
              onClick={() => {
                setReplyTo(null)
                if (editing) setText('')
                setEditing(null)
              }}
            >
              <X className="size-3" />
            </IconButton>
          </div>
        ) : null}
        <div className="flex flex-wrap items-end gap-2">
          <RichTextarea
            ref={box}
            value={text}
            onValueChange={onType}
            people={findPeople}
            effects={meSupporter}
            rank={meRank}
            wrapperClassName="min-w-0 flex-[1_1_12rem]"
            onKeyDown={(e) => {
              if (e.key === 'Enter' && !e.shiftKey) {
                e.preventDefault()
                void submit()
              }
            }}
            rows={Math.min(6, Math.max(1, text.split('\n').length))}
            placeholder={t('chat.pane.writeMessage')}
            aria-label={t('chat.pane.writeMessage')}
            className="kryo-radius block max-h-40 min-h-9 w-full resize-none overflow-y-auto border border-border bg-background px-3 py-2 text-sm text-foreground outline-none placeholder:text-muted-foreground focus:border-foreground"
          />
          <div className="ml-auto flex max-w-full shrink-0 flex-wrap items-end justify-end gap-2">
            <EmojiButton rank={meRank} target={box} value={text} onValueChange={onType} onPick={(token) => void sendSticker(token)} />
            <IconButton
              label={t('chat.pane.sendFile')}
              onClick={() =>
                void chatSendFile(peer.id)
                  .then((m) => m && setMessages((list) => (list.some((x) => x.msgId === m.msgId) ? list : [...list, m])))
                  .catch((e) => setError(errorText(e)))
              }
            >
              <Paperclip className="size-4" />
            </IconButton>
            <IconButton label={t('chat.pane.inviteToGame')} onClick={() => setInviting(true)}>
              <Gamepad2 className="size-4" />
            </IconButton>
            {meSupporter ? (
              <IconButton label={t('chat.pane.sendGif')} onClick={() => setGifOpen(true)}>
                <ImagePlay className="size-4" />
              </IconButton>
            ) : null}
            <Button variant="primary" size="sm" disabled={busySend || !text.trim() || counter < 0} onClick={() => submit()} aria-label={t('chat.pane.send')}>
              <Send className="size-3" />
            </Button>
          </div>
        </div>
        {counter < 200 ? (
          <Caption className={cn('text-right', counter < 0 && 'text-destructive')}>
            {meSupporter ? t('chat.pane.charsLeft', { count: String(counter) }) : t('chat.pane.charsLeftSupporters', { count: String(counter) })}
          </Caption>
        ) : null}
      </footer>
      )}

      {menu ? <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} /> : null}
      {reporting ? (
        <ReportDialog
          peer={
            group
              ? (() => {
                  const sender = messages.find((x) => x.msgId === reporting)?.senderUser ?? ''
                  return { id: sender, name: nameOf(sender) }
                })()
              : peer
          }
          conversation={group ? peer.id : undefined}
          messages={group ? messages.filter((x) => x.outgoing || x.senderUser === messages.find((y) => y.msgId === reporting)?.senderUser) : messages}
          around={reporting}
          onClose={() => setReporting(null)}
          onDone={(blocked) => {
            setReporting(null)
            setNotice(blocked ? t('chat.pane.reportedBlocked', { name: peer.name }) : t('chat.pane.reported'))
          }}
        />
      ) : null}

      {inviting ? (
        <InvitePicker
          peer={peer}
          games={games}
          onClose={() => setInviting(false)}
          onSent={() => setInviting(false)}
        />
      ) : null}

      {verifyOpen ? (
        <Modal
          title={t('chat.pane.verify', { name: peer.name })}
          onClose={() => setVerifyOpen(false)}
          footer={
            verify && verify.safetyNumber.length > 0 && !keyChanged ? (
              <Button
                variant={verify.verified ? 'outline' : 'primary'}
                onClick={() =>
                  void chatVerifyMark(peer.id, !verify.verified)
                    .then(loadVerify)
                    .catch((e) => setError(errorText(e)))
                }
              >
                {verify.verified ? t('chat.pane.removeVerification') : t('chat.pane.markVerified')}
              </Button>
            ) : (
              <Button onClick={() => setVerifyOpen(false)}>{t('chat.pane.close')}</Button>
            )
          }
        >
          {keyChanged ? (
            <p className="text-sm text-foreground">
              {t('chat.pane.verifyAfterChange', { name: peer.name })}
            </p>
          ) : verify && verify.safetyNumber.length > 0 ? (
            <>
              <p className="text-sm text-foreground">
                {t('chat.pane.compareNumbers', { name: peer.name })}
              </p>
              <div className="kryo-radius grid grid-cols-4 gap-x-4 gap-y-2 border border-border bg-background p-4 font-mono text-base tracking-wider text-foreground">
                {verify.safetyNumber.map((g, i) => (
                  <span key={i}>{g}</span>
                ))}
              </div>
              <p className="flex items-center gap-2 text-xs text-muted-foreground">
                {verify.verified ? (
                  <>
                    <ShieldCheck className="size-3.5 text-success" aria-hidden /> {t('chat.pane.youVerified', { name: peer.name })}
                  </>
                ) : (
                  t('chat.pane.notVerified')
                )}
              </p>
            </>
          ) : (
            <p className="text-sm text-foreground">
              {t('chat.pane.keyUnknown', { name: peer.name })}
            </p>
          )}
        </Modal>
      ) : null}

      {deleting ? (
        <Modal
          title={t('chat.pane.deleteTitle')}
          onClose={() => setDeleting(null)}
          footer={
            <>
              <Button onClick={() => setDeleting(null)}>{t('chat.pane.cancel')}</Button>
              <Button
                variant="danger"
                onClick={() => {
                  const m = deleting
                  setDeleting(null)
                  void chatDelete(m.msgId).catch((e) => setError(errorText(e)))
                }}
              >
                {t('chat.pane.delete')}
              </Button>
            </>
          }
        >
          <p className="text-sm text-foreground">{t('chat.pane.deleteBody', { name: peer.name })}</p>
        </Modal>
      ) : null}

      {settingsOpen ? (
        <ChatSettingsDialog
          available
          calls={canCall}
          onClose={() => {
            setSettingsOpen(false)
            // GIFs-straight-away may have changed under this conversation.
            void chatSettingsGet().then(setSettings).catch(() => {})
          }}
        />
      ) : null}

      {gifOpen ? (
        <GifPicker
          onClose={() => setGifOpen(false)}
          onPick={(g) => {
            setGifOpen(false)
            void chatSendGif(peer.id, g).catch((e) => setError(errorText(e)))
          }}
        />
      ) : null}
    </section>
  )
}

/** GIF search through kryo.to (supporters only, decided there). */
function GifPicker({ onClose, onPick }: { onClose: () => void; onPick: (g: Gif) => void }) {
  const { t } = useI18n()
  const [query, setQuery] = useState('')
  const [gifs, setGifs] = useState<Gif[]>([])
  const [attribution, setAttribution] = useState<string | undefined>()
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    const q = query.trim()
    const t = window.setTimeout(() => {
      setError(null)
      void chatGifSearch(q)
        .then((r) => {
          setGifs(r.gifs)
          setAttribution(r.attribution)
        })
        .catch((e) => setError(errorText(e)))
    }, q ? 350 : 0)
    return () => window.clearTimeout(t)
  }, [query])
  return (
    <Modal title={t('chat.pane.sendGif')} onClose={onClose} wide>
      <input
        autoFocus
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        placeholder={t('chat.gif.search')}
        aria-label={t('chat.gif.search')}
        className="kryo-pill h-9 w-full border border-border bg-background px-4 text-xs text-foreground outline-none placeholder:text-muted-foreground focus:border-foreground"
      />
      {error ? <p className="text-xs text-destructive">{error}</p> : null}
      <div className="grid grid-cols-3 gap-2 sm:grid-cols-4">
        {gifs.map((g) => (
          <button key={g.id} type="button" onClick={() => onPick(g)} className="kryo-radius overflow-hidden border border-border" title={g.title}>
            <Picture src={artSrc(g.url)} alt={g.title || 'GIF'} lazy className="aspect-square w-full" />
          </button>
        ))}
      </div>
      {attribution ? <Caption className="text-right">{attribution}</Caption> : null}
    </Modal>
  )
}
