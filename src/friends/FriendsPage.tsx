import { ProfileLink, TeamName } from '@/ui/TeamName'
import { Face } from '@/ui/Face'
import { leaves } from '@/ui/leave'
export { Face }
import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { useI18n } from '@/i18n'
import {
  Ban,
  BellOff,
  Gamepad2,
  Bell,
  Check,
  Ellipsis,
  Globe,
  History,
  MessageSquare,
  MessageSquarePlus,
  Phone,
  Pin,
  PinOff,
  Plus,
  Search,
  Settings2,
  Star,
  User,
  UserMinus,
  UserPlus,
  Users,
  X,
} from '@/ui/pixel-icons'
import { AsciiBar, Button, Caption, ContextMenu, IconButton, inputCls, Label, Modal, type MenuEntry } from '@/ui'
import type { Account } from '@/hooks/useAccount'
import { friendName, useFriends, type Friend, type FriendFace } from '@/hooks/useFriends'
import { PixelScene } from '@/ui/pixel-scene'
import { ChatSetup } from './ChatSetup'
import { ChatPane } from './ChatPane'
import { AddFriendDialog, AddFriendForm } from './AddFriendDialog'
import { ChatSettingsDialog } from './ChatSettings'
import {
  chatAccountDevices,
  chatSend,
  chatConversations,
  chatGroups,
  chatHistoryAnswer,
  chatHistoryAskAgain,
  chatHistoryDismiss,
  useChatHistory,
  chatMessageRequest,
  chatMessageRequestRespond,
  chatPeople,
  chatSetContext,
  groupConversationId,
  groupTarget,
  useChatStatus,
  parseFile,
  parseInvite,
  parseCall,
  callLine,
  type ChatMessage,
  type ChatPersonInfo,
  type ChatStatus,
  type Conversation,
  type GroupView,
  type AccountDevice,
  type HistoryOutgoing,
  type HistoryState,
  type Invite,
} from '@/lib/chat'
import { startCall } from '@/lib/calls'
import { followEmojiUsage, friendAction } from '@/lib/friends'
import { GroupCreateDialog, GroupMembersDialog } from './GroupDialogs'
import { RoomPane } from './RoomPane'
import type { InviteGame } from './InvitePicker'
import { call, errorText, on } from '@/lib/bridge'
import { plainRich } from '@/rich/rich-text'
import { cn } from '@/lib/utils'

/** Below this width the list and the conversation take turns (the web chat in a side panel, a phone). */
const NARROW = 720

type Menu = { x: number; y: number; items: MenuEntry[] }
type Asking = { title: string; body: string; confirm: string; run: () => Promise<unknown> }

/**
 * Friends & chat: everything social in one place, the same in Kryoto Desktop,
 * the web chat and the chat on kryo.to. Your friends by what they are doing,
 * requests to answer, people and groups to talk to, and the conversation.
 * Adding, answering, removing and blocking happen here too.
 */
export function FriendsPage({
  account,
  onProfile,
  onWeb,
  chatWith,
  games = [],
  onJoinInvite,
  list = 'friends',
  onConversation,
  onScanCode,
}: {
  account: Account
  onProfile: () => void
  /** Open a kryo.to page (a profile, privacy settings). */
  onWeb: (path: string) => void
  /** A `kryoto://chat/<username>` link to open, or a conversation a notice was about (a person's id, `g:<group>`); `at` makes each one new. */
  chatWith?: { username: string; at: number } | { id: string; at: number } | null
  /** Library games that can be invited to. */
  games?: InviteGame[]
  onJoinInvite?: (invite: Invite) => void
  /**
   * What the side list shows: your friends by what they are doing (the app,
   * the web chat), or your conversations, newest first (the chat on kryo.to,
   * where the site's own Friends tab lists the friends).
   */
  list?: 'friends' | 'chats'
  /** A conversation filled a narrow page, or left it: `close` goes back to the list (Kryoto Mobile's Back and tab bar). */
  onConversation?: (close: (() => void) | null) => void
  /** Read a QR code from a device that has the chat identity (a phone's camera); null when cancelled. */
  onScanCode?: () => Promise<string | null>
}) {
  const { t } = useI18n()
  const state = useFriends()
  const [search, setSearch] = useState('')
  const live = account.friends && state
  const needle = search.trim().toLowerCase()
  const matches = (f: FriendFace & { nickname?: string | null }) =>
    !needle || [f.nickname, f.displayName, f.username].some((v) => v?.toLowerCase().includes(needle))
  const favourites = live ? state.friends.filter((f) => f.favourite && matches(f)) : []
  const others = live ? state.friends.filter((f) => !f.favourite && matches(f)) : []
  const inGame = others.filter((f) => f.playing)
  const online = others.filter((f) => !f.playing && f.online)
  const offline = others.filter((f) => !f.playing && !f.online)

  // The list and the conversation side by side, or one at a time when narrow.
  const root = useRef<HTMLDivElement | null>(null)
  const [narrow, setNarrow] = useState(false)
  useLayoutEffect(() => {
    const el = root.current
    if (!el) return
    const measure = () => {
      const next = el.getBoundingClientRect().width < NARROW
      setNarrow((was) => (was === next ? was : next))
    }
    measure()
    // Changing the layout inside the observer's own callback is what browsers
    // report as "ResizeObserver loop completed with undelivered notifications"
    // (KB-0251): the change waits for the next frame instead.
    let frame = 0
    const ro = new ResizeObserver(() => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(measure)
    })
    ro.observe(el)
    return () => {
      cancelAnimationFrame(frame)
      ro.disconnect()
    }
  }, [])

  // Chat: who this device is in chat (kept through a short disconnect), which
  // conversation is open, and unread counts per friend.
  const chat = useChatStatus()
  const myIdRef = useRef<string | null>(null)
  if (chat?.state === 'online') myIdRef.current = chat.userId
  const chatOn = chat != null && ['online', 'connecting', 'offline'].includes(chat.state) && myIdRef.current != null
  const history = useChatHistory(chatOn)
  const [selected, setSelected] = useState<string | null>(null)
  const [unread, setUnread] = useState<Record<string, number>>({})
  const [conversations, setConversations] = useState<Conversation[]>([])
  const [chatsError, setChatsError] = useState<string | null>(null)
  // Group chats: the list, names of members who are not friends, dialogs.
  const groupsOn = !!account.groups
  const [groups, setGroups] = useState<GroupView[]>([])
  const [extraPeople, setExtraPeople] = useState<Record<string, ChatPersonInfo>>({})
  const [creatingGroup, setCreatingGroup] = useState(false)
  const [membersOf, setMembersOf] = useState<string | null>(null)

  // Friend management: the add dialog, a row's menu, a confirmation, and a
  // short line saying what just happened.
  const [adding, setAdding] = useState(false)
  const [settingsOpen, setSettingsOpen] = useState(false)
  const [menu, setMenu] = useState<Menu | null>(null)
  const [asking, setAsking] = useState<Asking | null>(null)
  const [flash, setFlash] = useState<{ ok: boolean; text: string } | null>(null)
  const [busy, setBusy] = useState<string | null>(null)
  useEffect(() => {
    if (!flash) return
    const t = window.setTimeout(() => setFlash(null), 4500)
    return () => window.clearTimeout(t)
  }, [flash])

  // People who are not friends: their requests, ours, and accepted chats.
  // `opened` and `answered` cover the moments before the next report arrives.
  const [opened, setOpened] = useState<FriendFace[]>([])
  const [answered, setAnswered] = useState<Record<string, 'accepted' | 'declined'>>({})
  const [composing, setComposing] = useState(false)
  const [to, setTo] = useState('')
  const [toError, setToError] = useState<string | null>(null)
  const [openingChat, setOpeningChat] = useState(false)
  const strangers = useMemo(() => {
    if (!live) return { requests: [] as FriendFace[], chats: [] as FriendFace[], outgoing: new Set<string>() }
    const friendIds = new Set(state.friends.map((f) => f.id))
    const hidden = new Set(state.hidden)
    const keep = (p: FriendFace) => !friendIds.has(p.id) && !hidden.has(p.username.toLowerCase()) && answered[p.id] !== 'declined'
    const mr = state.messageRequests
    const requests = mr.incoming.filter((p) => keep(p) && answered[p.id] !== 'accepted')
    const seen = new Set(requests.map((p) => p.id))
    const chats: FriendFace[] = []
    for (const p of [...mr.incoming.filter((p) => answered[p.id] === 'accepted'), ...mr.accepted, ...mr.outgoing, ...opened]) {
      if (keep(p) && !seen.has(p.id)) {
        seen.add(p.id)
        chats.push(p)
      }
    }
    const accepted = new Set(mr.accepted.map((p) => p.id))
    const outgoing = new Set([...mr.outgoing, ...opened].map((p) => p.id).filter((id) => !accepted.has(id)))
    return { requests, chats, outgoing }
  }, [live, state, opened, answered])
  const requestOf = (id: string): 'incoming' | 'outgoing' | undefined =>
    strangers.requests.some((p) => p.id === id) ? 'incoming' : strangers.outgoing.has(id) ? 'outgoing' : undefined
  const peer: (FriendFace & { nickname?: string | null }) | undefined =
    live && selected
      ? (state.friends.find((f) => f.id === selected) ?? [...strangers.requests, ...strangers.chats].find((p) => p.id === selected))
      : undefined
  const openGroup = selected?.startsWith('g:') ? groups.find((g) => groupTarget(g.id) === selected) : undefined

  // A conversation that no longer exists (a friend removed, a group left) closes.
  useEffect(() => {
    if (!selected || !live || selected === 'room') return
    if (selected.startsWith('g:') ? !openGroup && groups.length > 0 : !peer) setSelected(null)
  }, [selected, live, peer, openGroup, groups.length])

  // Load groups while chat is on, and again whenever one changes.
  useEffect(() => {
    if (!chatOn || !groupsOn) return
    let alive = true
    const load = () => void chatGroups().then((g) => alive && setGroups(g)).catch(() => {})
    load()
    const stop = on('chat-group-changed', load)
    return () => {
      alive = false
      void stop.then((f) => f())
    }
  }, [chatOn, groupsOn])

  // Names for group members who are not friends (kryo.to answers only for
  // people you share a group with).
  useEffect(() => {
    if (!live || groups.length === 0) return
    const known = new Set([...state.friends.map((f) => f.id), ...Object.keys(extraPeople), myIdRef.current ?? ''])
    const missing = [...new Set(groups.flatMap((g) => g.members.map((m) => m.userId)))].filter((id) => !known.has(id))
    if (missing.length === 0) return
    void chatPeople(missing)
      .then((r) => setExtraPeople((m) => ({ ...m, ...Object.fromEntries(r.people.map((p) => [p.id, p])) })))
      .catch(() => {})
  }, [groups, live, state, extraPeople])

  const nameOf = (id: string): string => {
    const f = live ? state.friends.find((x) => x.id === id) : undefined
    if (f) return friendName(f)
    const e = extraPeople[id]
    return e ? e.displayName || e.username : t('friends.page.someone')
  }
  // Your donation rank for rank emoji and stickers; an older kryo.to only says "a supporter".
  const myRank = account.rank !== undefined ? account.rank : account.supporter ? 'supporter' : null
  const usernameOf = (id: string): string | null => (live ? state.friends.find(f => f.id === id)?.username : null) ?? extraPeople[id]?.username ?? null

  // The engine learns names, supporter status and mutes from the lists.
  useEffect(() => {
    if (!live) return
    const people = [
      ...state.friends.map((f) => ({ id: f.id, name: friendName(f), supporter: f.supporter, muted: f.muted })),
      ...strangers.requests.map((p) => ({ id: p.id, name: friendName(p), supporter: p.supporter, muted: false, pending: true })),
      ...strangers.chats.map((p) => ({ id: p.id, name: friendName(p), supporter: p.supporter, muted: false })),
    ]
    const listed = new Set(people.map((p) => p.id))
    for (const e of Object.values(extraPeople)) {
      if (!listed.has(e.id)) people.push({ id: e.id, name: e.displayName || e.username, supporter: e.supporter, muted: false })
    }
    void chatSetContext(people, !!account.supporter).catch(() => {})
  }, [live, state, strangers, extraPeople, account.supporter])

  // The picker's "Frequently used" row follows the account (lib/friends.ts).
  useEffect(() => {
    if (live && !account.guest) followEmojiUsage(account.username || null)
  }, [live, account.username, account.guest])

  const refreshLists = () => void call('store_refresh_account').catch(() => {})

  const startChat = async () => {
    const username = to.trim().replace(/^@/, '')
    if (!username || openingChat) return
    setOpeningChat(true)
    setToError(null)
    try {
      const r = await chatMessageRequest(username)
      const face: FriendFace = { id: r.userId, username: r.username, displayName: r.name, avatarUrl: null, supporter: false }
      if (r.status !== 'friends') setOpened((list) => [face, ...list.filter((p) => p.id !== face.id)])
      setSelected(face.id)
      setComposing(false)
      setTo('')
      refreshLists()
    } catch (e) {
      setToError(errorText(e))
    } finally {
      setOpeningChat(false)
    }
  }

  // A chat link: a friend opens straight away; anyone else goes through the
  // message request (which also answers whether they can be messaged).
  const handledLink = useRef(0)
  useEffect(() => {
    if (!chatWith || handledLink.current === chatWith.at || !live || !chatOn) return
    handledLink.current = chatWith.at
    if ('id' in chatWith) {
      setSelected(chatWith.id)
      return
    }
    const name = chatWith.username.toLowerCase()
    const known = [...state.friends, ...strangers.requests, ...strangers.chats].find((p) => p.username.toLowerCase() === name)
    if (known) {
      setSelected(known.id)
      return
    }
    setComposing(true)
    setTo(chatWith.username)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [chatWith, live, chatOn])

  const respond = async (id: string, accept: boolean) => {
    await chatMessageRequestRespond(id, accept)
    setAnswered((a) => ({ ...a, [id]: accept ? 'accepted' : 'declined' }))
    if (!accept) setSelected(null)
    refreshLists()
  }

  useEffect(() => {
    if (!chatOn) return
    let alive = true
    const refresh = () =>
      void chatConversations()
        .then((list) => {
          if (!alive) return
          // People by their id; groups by their conversation id.
          setUnread(Object.fromEntries(list.map((c) => [c.peerUserId ?? c.id, c.unread])))
          setConversations(list)
          setChatsError(null)
        })
        .catch((e) => alive && setChatsError(errorText(e)))
    refresh()
    const stops = [on('chat-message', refresh), on('chat-updated', refresh), on('chat-read', refresh), on('chat-history-merged', refresh)]
    return () => {
      alive = false
      stops.forEach((p) => void p.then((f) => f()))
    }
  }, [chatOn, selected])

  /** Run a friends action and say how it went. */
  const act = useCallback(async (key: string, work: () => Promise<unknown>, done?: string) => {
    setBusy(key)
    try {
      await work()
      if (done) setFlash({ ok: true, text: done })
    } catch (e) {
      setFlash({ ok: false, text: errorText(e) })
    } finally {
      setBusy(null)
    }
  }, [])

  const openFriend = (f: FriendFace) => {
    if (chatOn) setSelected(f.id)
    else onWeb(`/user/${encodeURIComponent(f.username)}`)
  }
  const profileOf = (f: FriendFace) => onWeb(`/user/${encodeURIComponent(f.username)}`)

  const friendMenu = (f: Friend): MenuEntry[] => {
    const name = friendName(f)
    return [
      ...(chatOn ? [{ label: t('friends.page.message'), icon: <MessageSquare />, onSelect: () => setSelected(f.id) }] : []),
      // Suggestion #134: like Steam's Ask to join. A chat message they can answer
      // with an invite (Invite to play), which carries Kryoto Online's lobby.
      ...(chatOn && f.playing
        ? [
            {
              label: t('friends.page.askToJoin', { title: f.playing.title }),
              icon: <Gamepad2 />,
              onSelect: () =>
                void chatSend(f.id, `Can I join you in ${f.playing!.title}? Send me an invite from the chat when you can.`)
                  .then(() => setFlash({ ok: true, text: t('friends.page.askedToJoin', { name }) }))
                  .catch((e) => setFlash({ ok: false, text: errorText(e) })),
            },
          ]
        : []),
      ...(chatOn && account.voice
        ? [{ label: t('friends.page.call'), icon: <Phone />, onSelect: () => void startCall(f.id).catch((e) => setFlash({ ok: false, text: errorText(e) })) }]
        : []),
      { label: t('friends.page.viewProfile'), icon: <User />, onSelect: () => profileOf(f) },
      { separator: true },
      f.favourite
        ? { label: t('friends.page.unpin'), icon: <PinOff />, onSelect: () => void act(f.id, () => friendAction({ kind: 'favourite', userId: f.id, on: false })) }
        : { label: t('friends.page.pin'), icon: <Pin />, onSelect: () => void act(f.id, () => friendAction({ kind: 'favourite', userId: f.id, on: true })) },
      f.muted
        ? { label: t('friends.page.unmute'), icon: <Bell />, onSelect: () => void act(f.id, () => friendAction({ kind: 'mute', userId: f.id, on: false }), t('friends.page.unmuted', { name })) }
        : { label: t('friends.page.mute'), icon: <BellOff />, hint: t('friends.page.muteHint'), onSelect: () => void act(f.id, () => friendAction({ kind: 'mute', userId: f.id, on: true }), t('friends.page.muted', { name })) },
      { separator: true },
      {
        label: t('friends.page.removeFriend'),
        icon: <UserMinus />,
        danger: true,
        onSelect: () =>
          setAsking({
            title: t('friends.page.removeTitle', { name }),
            body: t('friends.page.removeBody'),
            confirm: t('friends.page.remove'),
            run: () => friendAction({ kind: 'remove', userId: f.id }),
          }),
      },
      {
        label: t('friends.page.block'),
        icon: <Ban />,
        danger: true,
        onSelect: () =>
          setAsking({
            title: t('friends.page.blockTitle', { name }),
            body: t('friends.page.blockBody'),
            confirm: t('friends.page.block'),
            run: () => friendAction({ kind: 'block', userId: f.id }),
          }),
      },
    ]
  }
  const showMenu = (f: Friend, x: number, y: number) => setMenu({ x, y, items: friendMenu(f) })

  const showList = !narrow || !selected
  const showPane = !narrow || !!selected
  const back = narrow ? () => setSelected(null) : undefined
  const paneOpen = narrow && !!selected
  useEffect(() => onConversation?.(paneOpen ? () => setSelected(null) : null), [paneOpen, onConversation])
  const noFriendsYet = live && state.friends.length === 0 && state.incoming.length === 0 && strangers.requests.length === 0
  const chatReady = chat?.state === 'online'

  return (
    <div ref={root} className={cn('grid h-full min-h-0 min-w-0 grow grid-rows-[minmax(0,1fr)] overflow-hidden', narrow ? 'grid-cols-[minmax(0,1fr)]' : 'grid-cols-[300px_minmax(0,1fr)]')}>
      {showList ? (
        <aside className={cn('grid min-h-0 min-w-0 grid-cols-[minmax(0,1fr)] overflow-hidden', list === 'chats' ? 'grid-rows-[auto_auto_1fr]' : 'grid-rows-[auto_auto_auto_1fr]', narrow ? 'bg-background' : 'border-r border-border bg-card/40')}>
          {list === 'friends' ? <SelfCard account={account} chat={chat} onProfile={onProfile} /> : null}
          <div className="flex min-w-0 gap-2 border-b border-border p-3">
            <label className={`kryo-pill flex h-8 w-0 min-w-0 grow items-center gap-2 border border-border px-3 text-[11px] text-muted-foreground focus-within:border-foreground${live ? '' : ' opacity-60'}`}>
              <Search className="size-3 shrink-0" aria-hidden />
              <input
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                disabled={!live}
                placeholder={list === 'chats' ? t('friends.page.searchConversations') : t('friends.common.searchFriends')}
                aria-label={list === 'chats' ? t('friends.page.searchConversations') : t('friends.common.searchFriends')}
                className="min-w-0 grow bg-transparent text-foreground outline-none placeholder:text-muted-foreground"
              />
            </label>
            {live && chatOn ? (
              <IconButton label={t('friends.page.newMessage')} aria-expanded={composing} onClick={() => setComposing((v) => !v)}>
                <MessageSquarePlus className="size-3.5" />
              </IconButton>
            ) : null}
            {list === 'friends' ? (
              <IconButton label={t('friends.page.addFriend')} disabled={!live} onClick={() => setAdding(true)}>
                <UserPlus className="size-3.5" />
              </IconButton>
            ) : null}
            {account.chat ? (
              <IconButton label={t('friends.page.chatSettings')} onClick={() => setSettingsOpen(true)}>
                <Settings2 className="size-3.5" />
              </IconButton>
            ) : null}
          </div>
          <div>
            {composing && live && chatOn ? (
              <form
                className="grid gap-2 border-b border-border p-3"
                onSubmit={(e) => {
                  e.preventDefault()
                  void startChat()
                }}
              >
                <div className="flex items-center justify-between">
                  <Caption>{t('friends.page.newMessage')}</Caption>
                  <IconButton label={t('friends.common.close')} className="size-6" onClick={() => setComposing(false)}>
                    <X className="size-3" />
                  </IconButton>
                </div>
                <div className="flex gap-2">
                  <input
                    autoFocus
                    value={to}
                    onChange={(e) => setTo(e.target.value)}
                    placeholder={t('friends.page.toPlaceholder')}
                    aria-label={t('friends.page.toLabel')}
                    className={inputCls}
                  />
                  <Button type="submit" size="sm" variant="primary" disabled={!to.trim() || openingChat}>
                    {t('friends.page.open')}
                  </Button>
                </div>
                {toError ? <p className="text-[11px] text-destructive">{toError}</p> : null}
                <p className="text-[11px] text-muted-foreground">{t('friends.page.toHint')}</p>
              </form>
            ) : null}
            {chatOn ? <HistoryNotice history={history} selfId={chat?.state === 'online' ? chat.deviceId : null} /> : null}
            {narrow && live && !chatReady && account.chat ? (
              <div className="border-b border-border p-3">
                <ChatSetup available onScan={onScanCode} />
              </div>
            ) : null}
          </div>
          {live && list === 'chats' ? (
            <ChatsList
              conversations={conversations}
              error={chatsError}
              needle={needle}
              faceOf={(id) => state.friends.find((f) => f.id === id) ?? [...strangers.requests, ...strangers.chats].find((p) => p.id === id) ?? extraPeople[id]}
              requests={strangers.requests}
              groups={groupsOn && chatOn ? groups : null}
              room={!!account.room && chatOn}
              chatOn={chatOn}
              unread={unread}
              selected={selected}
              myId={myIdRef.current}
              nameOf={nameOf}
              onOpen={setSelected}
              onProfile={profileOf}
              onNewGroup={() => setCreatingGroup(true)}
              onCompose={() => setComposing(true)}
              onMenu={(key, x, y) => {
                // A friend's conversation offers what the friends list does;
                // anything else (a group, someone who is not a friend) opens.
                const friend = state.friends.find((f) => f.id === key)
                setMenu({ x, y, items: friend ? friendMenu(friend) : [{ label: t('friends.page.open'), icon: <MessageSquare />, onSelect: () => setSelected(key) }] })
              }}
            />
          ) : live ? (
            <div className="grid content-start gap-5 overflow-auto p-3">
              {state.incoming.length > 0 ? (
                <div className="grid gap-1">
                  <GroupTitle title={t('friends.page.friendRequests')} count={state.incoming.length} />
                  {state.incoming.map((r) => (
                    <div key={r.requestId} className="kryo-radius flex items-center gap-2 border border-border bg-card px-2 py-1.5">
                      <ProfileLink username={r.username} onProfile={() => profileOf(r)} className={cn(WHO, 'grow text-left text-xs text-foreground')}>
                        <FriendRow f={r} label={friendName(r)} sub={t('friends.page.wantsToBeFriends')} />
                      </ProfileLink>
                      <IconButton
                        label={t('friends.page.accept', { name: friendName(r) })}
                        className="size-7 border-primary bg-primary text-primary-foreground hover:border-primary hover:text-primary-foreground hover:opacity-90"
                        disabled={busy === r.requestId}
                        onClick={() => void act(r.requestId, () => friendAction({ kind: 'respond', requestId: r.requestId, answer: 'accept' }), t('friends.addFriend.friendsNow', { name: friendName(r) }))}
                      >
                        <Check className="size-3.5" />
                      </IconButton>
                      <IconButton
                        label={t('friends.page.decline', { name: friendName(r) })}
                        className="size-7"
                        disabled={busy === r.requestId}
                        onClick={() => void act(r.requestId, () => friendAction({ kind: 'respond', requestId: r.requestId, answer: 'decline' }))}
                      >
                        <X className="size-3.5" />
                      </IconButton>
                    </div>
                  ))}
                </div>
              ) : null}
              {strangers.requests.length > 0 ? (
                <PeopleGroup title={t('friends.page.messageRequests')} list={strangers.requests} unread={unread} selected={selected} onOpen={openFriend} onProfile={profileOf} />
              ) : null}
              {favourites.length > 0 ? (
                <FriendGroup title={t('friends.page.groupPinned')} list={favourites} unread={unread} selected={selected} onOpen={openFriend} onProfile={profileOf} onMenu={showMenu} />
              ) : null}
              {inGame.length > 0 ? (
                <FriendGroup title={t('friends.page.groupInGame')} list={inGame} unread={unread} selected={selected} onOpen={openFriend} onProfile={profileOf} onMenu={showMenu} />
              ) : null}
              {online.length > 0 ? (
                <FriendGroup title={t('friends.page.groupOnline')} list={online} unread={unread} selected={selected} onOpen={openFriend} onProfile={profileOf} onMenu={showMenu} />
              ) : null}
              {offline.length > 0 || state.friends.length === 0 || (needle && others.length === 0) ? (
                <FriendGroup
                  title={inGame.length + online.length + favourites.length > 0 ? t('friends.page.groupOffline') : t('friends.page.groupFriends')}
                  list={offline}
                  empty={
                    needle
                      ? others.length === 0 && favourites.length === 0
                        ? t('friends.page.nobodyMatches')
                        : undefined
                      : state.friends.length === 0
                        ? t('friends.page.noFriendsYet')
                        : undefined
                  }
                  unread={unread}
                  selected={selected}
                  onOpen={openFriend}
                  onProfile={profileOf}
                  onMenu={showMenu}
                  action={state.friends.length === 0 && !needle ? { label: t('friends.page.addFriend'), onClick: () => setAdding(true) } : undefined}
                />
              ) : null}
              {state.sent.length > 0 && !needle ? (
                <div className="grid gap-1">
                  <GroupTitle title={t('friends.page.sentRequests')} count={state.sent.length} />
                  {state.sent.map((r) => (
                    <div key={r.requestId} className="kryo-radius flex items-center gap-2 px-2 py-1">
                      <ProfileLink username={r.username} onProfile={() => profileOf(r)} className={cn(WHO, 'grow text-left text-xs text-muted-foreground')}>
                        <FriendRow f={r} label={friendName(r)} sub={t('friends.page.waitingForThem')} />
                      </ProfileLink>
                      <IconButton
                        label={t('friends.page.takeBack', { name: friendName(r) })}
                        className="size-6"
                        disabled={busy === r.requestId}
                        onClick={() => void act(r.requestId, () => friendAction({ kind: 'respond', requestId: r.requestId, answer: 'cancel' }), t('friends.page.takenBack'))}
                      >
                        <X className="size-3" />
                      </IconButton>
                    </div>
                  ))}
                </div>
              ) : null}
              {strangers.chats.length > 0 ? (
                <PeopleGroup title={t('friends.page.otherChats')} list={strangers.chats} unread={unread} selected={selected} onOpen={openFriend} onProfile={profileOf} />
              ) : null}
              {account.room && chatOn ? (
                <button
                  type="button"
                  onClick={() => setSelected('room')}
                  aria-current={selected === 'room' ? 'true' : undefined}
                  className={`kryo-radius flex items-center gap-2.5 px-2 py-1.5 text-left text-xs text-foreground transition-colors hover:bg-secondary${selected === 'room' ? ' bg-secondary' : ''}`}
                >
                  <span className="kryo-pill grid size-7 shrink-0 place-items-center bg-secondary">
                    <Globe className="size-3.5 text-muted-foreground" aria-hidden />
                  </span>
                  <span className="grid min-w-0">
                    <span>{t('friends.page.publicRoom')}</span>
                    <span className="text-[10px] text-muted-foreground">{t('friends.page.publicRoomSub')}</span>
                  </span>
                </button>
              ) : null}
              {groupsOn && chatOn ? (
                <div className="grid gap-1">
                  <Caption className="mb-1 flex items-center justify-between">
                    <span>{t('friends.page.groupChats')}</span>
                    <button type="button" className="flex items-center gap-1 normal-case tracking-normal hover:text-foreground" onClick={() => setCreatingGroup(true)}>
                      <Plus className="size-3" aria-hidden /> {t('friends.page.newGroup')}
                    </button>
                  </Caption>
                  {groups.length === 0 ? (
                    <p className="kryo-radius border border-dashed border-border px-3 py-2.5 text-[11px] text-muted-foreground">{t('friends.page.startGroup')}</p>
                  ) : null}
                  {groups.map((g) => {
                    const key = groupTarget(g.id)
                    const n = unread[groupConversationId(g.id)] ?? 0
                    return (
                      <button
                        key={g.id}
                        type="button"
                        onClick={() => setSelected(key)}
                        aria-current={selected === key ? 'true' : undefined}
                        className={`kryo-radius flex items-center justify-between gap-2 px-2 py-1.5 text-left text-xs text-foreground transition-colors hover:bg-secondary${selected === key ? ' bg-secondary' : ''}`}
                      >
                        <span className="flex min-w-0 items-center gap-2.5">
                          <span className="kryo-pill grid size-7 shrink-0 place-items-center bg-secondary">
                            <Users className="size-3.5 text-muted-foreground" aria-hidden />
                          </span>
                          <span className="grid min-w-0">
                            <span className="truncate">{g.name}</span>
                            <span className="text-[10px] text-muted-foreground">{t('friends.page.people', { count: String(g.members.length) })}</span>
                          </span>
                        </span>
                        {n ? <Unread n={n} /> : null}
                      </button>
                    )
                  })}
                </div>
              ) : null}
              {/* Everyone's Find players posts, for every online game (each game's own are on its Library page). */}
              {account.looking ? (
                <button type="button" className="justify-self-start text-[11px] text-muted-foreground underline-offset-2 hover:text-foreground hover:underline" onClick={() => onWeb('/looking-to-play')}>
                  {t('friends.page.lookingToPlay')}
                </button>
              ) : null}
              <button type="button" className="justify-self-start text-[11px] text-muted-foreground underline-offset-2 hover:text-foreground hover:underline" onClick={() => onWeb('/friends')}>
                {t('friends.page.privacy')}
              </button>
            </div>
          ) : (
            <ListSkeleton missing={!account.friends} />
          )}
        </aside>
      ) : null}

      {creatingGroup && live ? (
        <GroupCreateDialog
          friends={state.friends}
          onClose={() => setCreatingGroup(false)}
          onCreated={(g) => {
            setCreatingGroup(false)
            setGroups((list) => [g, ...list.filter((x) => x.id !== g.id)])
            setSelected(groupTarget(g.id))
          }}
        />
      ) : null}
      {membersOf && myIdRef.current && live
        ? (() => {
            const g = groups.find((x) => x.id === membersOf)
            return g ? (
              <GroupMembersDialog
                group={g}
                myId={myIdRef.current}
                friends={state.friends}
                nameOf={nameOf}
                usernameOf={usernameOf}
                onClose={() => setMembersOf(null)}
                onLeft={() => {
                  setMembersOf(null)
                  setSelected(null)
                  setGroups((list) => list.filter((x) => x.id !== g.id))
                }}
              />
            ) : null
          })()
        : null}

      {!showPane ? null : selected === 'room' && chatOn && account.room ? (
        <RoomPane myUsername={account.username} meSupporter={!!account.supporter} meRank={myRank} onProfile={(u) => onWeb(`/user/${encodeURIComponent(u)}`)} onBack={back} />
      ) : openGroup && chatOn && myIdRef.current ? (
        <ChatPane
          key={selected ?? ''}
          peer={{ id: groupTarget(openGroup.id), name: openGroup.name, supporter: false }}
          myId={myIdRef.current}
          meSupporter={!!account.supporter}
          meRank={myRank}
          onProfile={() => {}}
          games={games}
          onJoinInvite={onJoinInvite}
          group={openGroup}
          nameOf={nameOf}
          usernameOf={usernameOf}
          onMembers={() => setMembersOf(openGroup.id)}
          onBack={back}
        />
      ) : peer && chatOn && myIdRef.current ? (
        <ChatPane
          key={peer.id}
          peer={{ id: peer.id, name: friendName(peer), supporter: peer.supporter, rank: peer.rank }}
          face={peer}
          myId={myIdRef.current}
          meSupporter={!!account.supporter}
          meRank={myRank}
          onProfile={() => profileOf(peer)}
          request={requestOf(peer.id)}
          onRespond={(accept) => respond(peer.id, accept)}
          canCall={!!account.voice}
          games={games}
          onJoinInvite={onJoinInvite}
          onBack={back}
        />
      ) : narrow ? null : (
        <section className="grid min-h-0 min-w-0 place-content-center justify-items-center gap-6 overflow-auto p-10 text-center">
          <PixelScene name="chat" className="text-foreground" />
          {!account.friends ? (
            <div className="grid max-w-sm gap-2">
              <Label>{t('friends.page.label')}</Label>
              <p className="text-sm text-muted-foreground">{t('friends.page.notOn')}</p>
            </div>
          ) : noFriendsYet ? (
            <div className="grid w-full max-w-md gap-5 text-left">
              <div className="grid gap-2 text-center">
                <Label>{t('friends.page.label')}</Label>
                <p className="text-2xl font-bold text-foreground">{t('friends.page.firstFriendTitle')}</p>
                <p className="text-sm text-muted-foreground">{t('friends.page.firstFriendBody')}</p>
              </div>
              <AddFriendForm />
              <Button className="justify-self-center" onClick={() => setAdding(true)}>
                {t('friends.page.shareInviteLink')}
              </Button>
            </div>
          ) : (
            <div className="grid gap-2">
              <Label>{t('friends.page.label')}</Label>
              <p className="text-2xl font-bold text-foreground">{chatOn ? t('friends.page.pickSomeone') : t('friends.page.inOnePlace')}</p>
            </div>
          )}
          {account.friends ? <ChatSetup available={!!account.chat} onScan={onScanCode} /> : null}
        </section>
      )}

      {flash ? (
        <p
          ref={leaves}
          role="status"
          className={cn(
            'kryo-pill kryo-toast pointer-events-none fixed bottom-14 left-1/2 z-[650] max-w-[min(90vw,420px)] -translate-x-1/2 truncate px-4 py-2 text-xs shadow-2xl',
            flash.ok ? 'bg-primary text-primary-foreground' : 'bg-destructive text-destructive-foreground',
          )}
        >
          {flash.text}
        </p>
      ) : null}
      {adding ? <AddFriendDialog onClose={() => setAdding(false)} /> : null}
      {settingsOpen ? <ChatSettingsDialog available={!!account.chat} calls={!!account.voice} onClose={() => setSettingsOpen(false)} /> : null}
      {menu ? <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} /> : null}
      {asking ? (
        <Modal
          title={asking.title}
          onClose={() => setAsking(null)}
          footer={
            <>
              <Button onClick={() => setAsking(null)}>{t('friends.common.cancel')}</Button>
              <Button
                variant="danger"
                onClick={() => {
                  const a = asking
                  setAsking(null)
                  void act('confirm', a.run, a.confirm === t('friends.page.block') ? t('friends.page.blocked') : t('friends.page.removed'))
                }}
              >
                {asking.confirm}
              </Button>
            </>
          }
        >
          <p className="text-sm text-foreground">{asking.body}</p>
        </Modal>
      ) : null}
    </div>
  )
}

type Translate = ReturnType<typeof useI18n>['t']

/** "Set up 4 min ago on your account.", "Set up on 3 Nov on your account.": when a device joined the account. */
function setUpWhen(ms: number, t: Translate): string {
  const ago = Date.now() - ms
  if (!ms || ago < 0) return t('friends.history.setUp')
  if (ago < 60_000) return t('friends.history.setUpJustNow')
  if (ago < 3_600_000) return t('friends.history.setUpMinAgo', { mins: String(Math.round(ago / 60_000)) })
  return t('friends.history.setUpOn', { date: new Date(ms).toLocaleDateString(undefined, { day: 'numeric', month: 'short' }) })
}

/**
 * Past messages between this account's devices (KB-0254), on both ends, in
 * words that say what is happening and what to do: which device it waits
 * for and whether that one is online, how far it got and how long is left,
 * that it pauses and carries on by itself when a device goes offline or to
 * sleep, and that closing Kryoto loses nothing. One block each, in the list's
 * own space.
 */
function HistoryNotice({ history, selfId }: { history: HistoryState; selfId: string | null }) {
  const { t } = useI18n()
  const { incoming, outgoing } = history
  const waitingIn = incoming && incoming.state !== 'done'
  const waitingOut = outgoing.some((o) => o.state === 'waiting')
  const others = useOtherDevices(!!waitingIn || waitingOut, selfId)
  const inRate = useRate(incoming && incoming.state === 'receiving' && !incoming.quiet ? incoming.received : null, incoming?.transferId ?? '')
  if (!incoming && outgoing.length === 0) return null
  const row = 'grid gap-2 border-b border-border p-3 text-[11px] text-muted-foreground'
  const head = (text: string, done?: string) => (
    <div className="flex items-start gap-2">
      <History className="mt-px size-3.5 shrink-0 text-foreground" aria-hidden />
      <p className="min-w-0 grow text-foreground" role="status">{text}</p>
      {done ? (
        <IconButton label={t('friends.common.close')} className="size-6 shrink-0" onClick={() => void chatHistoryDismiss(done)}>
          <X className="size-3" />
        </IconButton>
      ) : null}
    </div>
  )
  const online = others?.filter((d) => d.online) ?? []
  const names = (list: AccountDevice[]) => joinNames(list.map((d) => deviceLabel(d, t)), t)
  const from = incoming?.from ? cleanName(incoming.from, t) : t('friends.history.otherDevice')
  return (
    <>
      {incoming ? (
        <div className={row} data-history="incoming">
          {incoming.state === 'waiting' && incoming.expired ? (
            <>
              {head(t('friends.history.noneSent'), incoming.transferId)}
              <p>{t('friends.history.noneSentBody')}</p>
              <div className="flex flex-wrap gap-2">
                <Button size="sm" variant="outline" onClick={() => void chatHistoryAskAgain()}>
                  {t('friends.history.askAgain')}
                </Button>
              </div>
            </>
          ) : incoming.state === 'waiting' ? (
            <>
              {online.length > 0
                ? head(t('friends.history.onlineThere', { count: online.length, names: names(online) }))
                : head(others && others.length > 0 ? t('friends.history.waitingFor', { count: others.length, names: names(others) }) : t('friends.history.waitingForOther'))}
              <p>
                {online.length > 0
                  ? t('friends.history.asksThere')
                  : t('friends.history.onlyOnDevices')}
              </p>
              {incoming.quiet ? (
                <div className="flex flex-wrap items-center gap-2">
                  <Button size="sm" variant="outline" onClick={() => void chatHistoryAskAgain()}>
                    {t('friends.history.askAgain')}
                  </Button>
                  <span>{t('friends.history.askOnceMore')}</span>
                </div>
              ) : null}
            </>
          ) : incoming.state === 'receiving' ? (
            <>
              {head(
                incoming.quiet
                  ? t('friends.history.pausedFrom', { from })
                  : incoming.total
                    ? t('friends.history.moving', { from, part: String(Math.min(incoming.received, incoming.total)), total: String(incoming.total), percent: pct(incoming.received, incoming.total) })
                    : t('friends.history.movingUnknown', { from, part: String(Math.min(incoming.received, incoming.total)) }),
              )}
              <AsciiBar fraction={incoming.total ? incoming.received / incoming.total : null} cells={22} className="text-foreground/80" />
              <p>
                {incoming.quiet
                  ? t('friends.history.carriesOnFrom', { part: String(incoming.received), from })
                  : t('friends.history.closingPauses', { left: timeLeft(inRate, incoming.total - incoming.received, t) ?? t('friends.history.workingOut') })}
              </p>
            </>
          ) : (
            head(t('friends.history.received', { count: incoming.total, n: String(incoming.total), from }), incoming.transferId)
          )}
        </div>
      ) : null}
      {outgoing.map((o) => (
        <OutgoingNotice key={o.transferId} o={o} row={row} head={head} online={others?.find((d) => d.id === o.deviceId)?.online ?? null} />
      ))}
    </>
  )
}

function OutgoingNotice({ o, row, head, online }: { o: HistoryOutgoing; row: string; head: (text: string, done?: string) => React.ReactNode; online: boolean | null }) {
  const { t } = useI18n()
  const rate = useRate(o.state === 'sending' ? o.sent : null, o.transferId)
  const to = cleanName(o.deviceName, t)
  return (
    <div className={row} data-history="outgoing">
      {o.state === 'asking' ? (
        <>
          {head(t('friends.history.sendTo', { to }))}
          <p>
            {o.fresh ? t('friends.history.setUpBody', { setUp: setUpWhen(o.createdAtMs, t) }) : t('friends.history.setUpBodyCheck', { setUp: setUpWhen(o.createdAtMs, t) })}
          </p>
          <div className="flex flex-wrap gap-2">
            <Button size="sm" variant={o.fresh ? 'primary' : 'outline'} onClick={() => chatHistoryAnswer(o.transferId, true)}>
              {t('friends.history.send')}
            </Button>
            <Button size="sm" variant={o.fresh ? 'outline' : 'primary'} onClick={() => chatHistoryAnswer(o.transferId, false)}>
              {t('friends.history.notNow')}
            </Button>
          </div>
        </>
      ) : o.state === 'sending' ? (
        <>
          {head(
            o.total
              ? t('friends.history.sending', { to, part: String(Math.min(o.sent, o.total)), total: String(o.total), percent: pct(o.sent, o.total) })
              : t('friends.history.sendingUnknown', { to, part: String(Math.min(o.sent, o.total)) }),
          )}
          <AsciiBar fraction={o.total ? o.sent / o.total : null} cells={22} className="text-foreground/80" />
          <p>{t('friends.history.keepOpen', { left: timeLeft(rate, o.total - o.sent, t) ?? t('friends.history.workingOut') })}</p>
        </>
      ) : o.state === 'waiting' ? (
        <>
          {head(online ? t('friends.history.backOnline', { to }) : t('friends.history.pausedAt', { part: String(o.sent), total: String(o.total), to }))}
          <p>{t('friends.history.carriesOnWhen', { to })}</p>
        </>
      ) : (
        head(t('friends.history.sent', { count: o.total, n: String(o.total), to }), o.transferId)
      )}
    </div>
  )
}

/** "Chat on DESKTOP-1" as the person named the device: the name, without the prefix chat gives it. */
function cleanName(name: string, t: Translate) {
  return name.replace(/^chat on\s+/i, '').trim() || t('friends.history.otherDevice')
}

function deviceLabel(d: AccountDevice, t: Translate) {
  const name = cleanName(d.name, t)
  return d.kind === 'web' ? t('friends.history.browserDevice', { name }) : name
}

function joinNames(list: string[], t: Translate) {
  if (list.length <= 1) return list[0] ?? t('friends.history.otherDevice')
  if (list.length === 2) return t('friends.history.orNames', { first: list[0], last: list[1] })
  return t('friends.history.orNames', { first: list.slice(0, -1).join(', '), last: list[list.length - 1] })
}

function pct(n: number, total: number) {
  return `${Math.min(100, Math.floor((n / Math.max(1, total)) * 100))}%`
}

/** Parts per second, from when the count was first seen moving; null until it has moved. */
function useRate(count: number | null, key: string): number | null {
  const first = useRef<{ key: string; at: number; count: number } | null>(null)
  const [rate, setRate] = useState<number | null>(null)
  useEffect(() => {
    if (count === null) {
      first.current = null
      setRate(null)
      return
    }
    const f = first.current
    if (!f || f.key !== key || count < f.count) {
      first.current = { key, at: Date.now(), count }
      setRate(null)
      return
    }
    const secs = (Date.now() - f.at) / 1000
    if (count > f.count && secs >= 2) setRate((count - f.count) / secs)
  }, [count, key])
  return rate
}

function timeLeft(rate: number | null, left: number, t: Translate): string | null {
  if (!rate || rate <= 0 || left <= 0) return null
  const secs = Math.ceil(left / rate)
  if (secs < 60) return t('friends.history.lessThanMinute')
  const mins = Math.round(secs / 60)
  return mins < 60 ? t('friends.history.aboutMinutes', { mins: String(mins) }) : t('friends.history.aboutHours', { hours: String(Math.round(mins / 60)) })
}

/** The account's other chat devices, online or not, asked every 20 s while a transfer waits on one. */
function useOtherDevices(active: boolean, selfId: string | null): AccountDevice[] | null {
  const [list, setList] = useState<AccountDevice[] | null>(null)
  useEffect(() => {
    if (!active) return
    let alive = true
    const ask = () =>
      void chatAccountDevices()
        .then((d) => alive && setList(d.devices.filter((x) => x.id !== selfId)))
        .catch(() => {})
    ask()
    const t = window.setInterval(ask, 20_000)
    return () => {
      alive = false
      window.clearInterval(t)
    }
  }, [active, selfId])
  return active ? list : null
}

/** You: picture, name, and whether chat is connected on this device. */
function SelfCard({ account, chat, onProfile }: { account: Account; chat: ChatStatus | null; onProfile: () => void }) {
  const { t } = useI18n()
  const name = account.displayName || account.username
  const line: { text: string; tone: 'on' | 'wait' | 'off' } =
    chat?.state === 'online'
      ? { text: t('friends.self.online'), tone: 'on' }
      : !chat || chat.state === 'connecting'
        ? { text: t('friends.self.connecting'), tone: 'wait' }
        : chat.state === 'offline'
          ? { text: t('friends.self.reconnecting'), tone: 'wait' }
          : chat.state === 'locked'
            ? { text: t('friends.self.locked'), tone: 'off' }
            : { text: t('friends.self.off'), tone: 'off' }
  return (
    <ProfileLink username={account.guest ? null : account.username} onProfile={onProfile} className="kryo-square flex items-center gap-3 border-b border-border p-4 text-left transition-colors hover:bg-secondary focus-visible:outline-2 focus-visible:outline-primary">
      <Face url={account.avatarUrl} name={name} className="size-10 text-sm" />
      <span className="grid min-w-0">
        <b className="truncate text-sm text-foreground"><TeamName username={account.guest ? null : account.username}>{name}</TeamName></b>
        <span
          className={cn(
            'flex items-center gap-1.5 text-[10px] uppercase tracking-wider',
            line.tone === 'on' ? 'text-success' : line.tone === 'wait' ? 'text-warning' : 'text-muted-foreground',
          )}
        >
          <span data-tone={line.tone} className={cn('k-lamp kryo-square size-1.5', line.tone === 'on' ? 'bg-success' : line.tone === 'wait' ? 'bg-warning' : 'bg-muted-foreground')} />
          {line.text}
        </span>
      </span>
    </ProfileLink>
  )
}

function Unread({ n }: { n: number }) {
  const { t } = useI18n()
  return (
    <span className="kryo-pill bg-primary px-1.5 text-[10px] font-bold tabular-nums text-primary-foreground" aria-label={t('friends.page.unread', { count: String(n) })}>
      {n > 99 ? '99+' : n}
    </span>
  )
}

function GroupTitle({ title, count }: { title: string; count?: number }) {
  return (
    <Caption className="mb-1 flex items-center justify-between px-1">
      <span>{title}</span>
      {count !== undefined ? <span className="tabular-nums">{count}</span> : null}
    </Caption>
  )
}

/**
 * A row that opens a conversation, with the person's face and name a link to their profile (workspace
 * AGENTS.md). The link is never inside the row's button: the button lies under the whole row, and only
 * the links in it take the pointer.
 */
function OpenRow({
  open,
  current,
  labelledBy,
  title,
  className,
  onContextMenu,
  children,
  after,
}: {
  open: () => void
  current: boolean
  /** The name in the row, which also names the button. */
  labelledBy: string
  title?: string
  className?: string
  onContextMenu?: (e: React.MouseEvent) => void
  children: React.ReactNode
  /** Controls of their own beside the row (its menu), over it. */
  after?: React.ReactNode
}) {
  return (
    <div className={cn('kryo-radius group relative flex items-center transition-colors hover:bg-secondary', current && 'bg-secondary')} onContextMenu={onContextMenu}>
      <button type="button" onClick={open} aria-current={current ? 'true' : undefined} aria-labelledby={labelledBy} title={title} className="kryo-radius absolute inset-0" />
      <span className={cn('pointer-events-none relative flex min-w-0 grow items-center text-left text-xs text-foreground [&_a]:pointer-events-auto', className)}>{children}</span>
      {after}
    </div>
  )
}

/** The face and name in a row, as one link to the profile. */
const WHO = 'group/who flex min-w-0 focus-visible:outline-2 focus-visible:outline-primary'

function FriendRow({ f, label, sub, nameId }: { f: FriendFace & Partial<Pick<Friend, 'online' | 'playing'>>; label: string; sub?: string; nameId?: string }) {
  const { t } = useI18n()
  const dot = f.playing || f.online
  const line = f.playing ? t('friends.status.playing', { title: f.playing.title }) : sub ?? (f.online ? t('friends.status.online') : null)
  return (
    <span className="flex min-w-0 items-center gap-2.5">
      <span className="relative shrink-0">
        <Face url={f.avatarUrl} name={label} className="size-7 text-[10px]" />
        {dot ? (
          <span
            className={`k-lamp kryo-square absolute -bottom-0.5 -right-0.5 size-2.5 border-2 border-card ${f.playing ? 'bg-primary' : 'bg-success'}`}
            aria-hidden
          />
        ) : null}
      </span>
      <span className="grid min-w-0">
        <span id={nameId} className="truncate group-hover/who:underline"><TeamName username={f.username}>{label}</TeamName></span>
        {line ? <span className={cn('truncate text-[10px]', f.playing ? 'text-foreground/80' : 'text-muted-foreground')}>{line}</span> : null}
      </span>
    </span>
  )
}

function FriendGroup({
  title,
  list,
  empty,
  unread,
  selected,
  onOpen,
  onProfile,
  onMenu,
  action,
}: {
  title: string
  list: Friend[]
  empty?: string
  unread: Record<string, number>
  selected: string | null
  onOpen: (f: FriendFace) => void
  onProfile: (f: FriendFace) => void
  onMenu: (f: Friend, x: number, y: number) => void
  action?: { label: string; onClick: () => void }
}) {
  const { t } = useI18n()
  const ids = useId()
  return (
    <div className="grid gap-0.5">
      <GroupTitle title={title} count={list.length} />
      {list.length === 0 && empty ? (
        <div className="kryo-radius grid justify-items-start gap-2 border border-dashed border-border px-3 py-2.5 text-[11px] text-muted-foreground">
          {empty}
          {action ? (
            <Button size="sm" onClick={action.onClick}>
              <UserPlus className="size-3" aria-hidden />
              {action.label}
            </Button>
          ) : null}
        </div>
      ) : null}
      {list.map((f) => (
        <OpenRow
          key={f.id}
          open={() => onOpen(f)}
          current={selected === f.id}
          labelledBy={`${ids}${f.id}`}
          title={f.nickname ? t('friends.page.nicknameTitle', { name: f.displayName || f.username, nickname: f.nickname }) : `@${f.username}`}
          className="justify-between gap-2 px-2 py-1.5"
          onContextMenu={(e) => {
            e.preventDefault()
            onMenu(f, e.clientX, e.clientY)
          }}
          after={
            <button
              type="button"
              aria-label={t('friends.page.moreFor', { name: friendName(f) })}
              title={t('friends.page.more')}
              aria-haspopup="menu"
              onClick={(e) => {
                const r = e.currentTarget.getBoundingClientRect()
                onMenu(f, r.left, r.bottom + 4)
              }}
              className="kryo-pill absolute right-1.5 grid size-6 place-items-center text-muted-foreground opacity-0 transition-opacity hover:bg-background hover:text-foreground focus-visible:opacity-100 group-hover:opacity-100"
            >
              <Ellipsis className="size-3.5" />
            </button>
          }
        >
          <ProfileLink username={f.username} onProfile={() => onProfile(f)} className={WHO}>
            <FriendRow f={f} label={friendName(f)} nameId={`${ids}${f.id}`} />
          </ProfileLink>
          <span className="flex shrink-0 items-center gap-1 pr-7 text-muted-foreground">
            {unread[f.id] ? <Unread n={unread[f.id]!} /> : null}
            {f.muted ? <BellOff className="size-3" aria-label={t('friends.page.mutedIcon')} /> : null}
            {f.favourite ? <Star className="size-3 fill-current" aria-label={t('friends.page.pinnedIcon')} /> : null}
          </span>
        </OpenRow>
      ))}
    </div>
  )
}

/** Non-friends you can chat with: rows like friends, without pins or mutes. */
function PeopleGroup({
  title,
  list,
  unread,
  selected,
  onOpen,
  onProfile,
}: {
  title: string
  list: FriendFace[]
  unread: Record<string, number>
  selected: string | null
  onOpen: (f: FriendFace) => void
  onProfile: (f: FriendFace) => void
}) {
  const ids = useId()
  return (
    <div className="grid gap-0.5">
      <GroupTitle title={title} count={list.length} />
      {list.map((p) => (
        <OpenRow key={p.id} open={() => onOpen(p)} current={selected === p.id} labelledBy={`${ids}${p.id}`} title={`@${p.username}`} className="justify-between gap-2 px-2 py-1.5">
          <ProfileLink username={p.username} onProfile={() => onProfile(p)} className={WHO}>
            <FriendRow f={p} label={friendName(p)} nameId={`${ids}${p.id}`} />
          </ProfileLink>
          {unread[p.id] ? <Unread n={unread[p.id]!} /> : null}
        </OpenRow>
      ))}
    </div>
  )
}

/** While the list loads: rows the shape of the real ones. */
function ListSkeleton({ missing }: { missing: boolean }) {
  const { t } = useI18n()
  if (missing) return <p className="p-4 text-[11px] text-muted-foreground">{t('friends.page.notOn')}</p>
  return (
    <div className="grid content-start gap-2 p-3" aria-busy="true" aria-label={t('friends.page.loading')}>
      {[0, 1, 2, 3].map((i) => (
        <span key={i} className="flex items-center gap-2.5 px-2 py-1.5">
          <span className="kryo-pill kryo-shimmer size-7 bg-secondary" />
          <span className="kryo-radius kryo-shimmer h-3 w-28 bg-secondary" />
        </span>
      ))}
    </div>
  )
}

/** One line of what was said last, as a list shows it. */
function preview(m: ChatMessage | null, myId: string | null, nameOf: (id: string) => string, group: boolean, t: Translate): string {
  if (!m) return ''
  const mine = m.outgoing || m.senderUser === myId
  const sender = !mine && group ? nameOf(m.senderUser) : null
  const who = (text: string) => (mine ? t('friends.chats.previewYou', { text }) : sender !== null ? t('friends.chats.previewMember', { name: sender, text }) : text)
  if (m.deleted) return who(t('friends.chats.messageDeleted'))
  if (m.kind === 'gif') return who('GIF')
  if (m.kind === 'file') return who(t('friends.chats.file', { name: parseFile(m.body)?.name ?? '' }))
  if (m.kind === 'invite') return who(t('friends.chats.gameInvite', { title: parseInvite(m.body)?.title ?? '' }))
  if (m.kind === 'call') {
    const c = parseCall(m.body)
    return c ? callLine(c, myId, nameOf(m.outgoing ? '' : m.senderUser)) : t('friends.chats.call')
  }
  // As it reads, not as it was typed: no marks or ids, and spoilers stay hidden.
  return who(plainRich(m.body.replace(/<@(\d{1,20})>/g, (_, id: string) => `@${nameOf(id)}`)).replace(/\s+/g, ' '))
}

/** When, as short as a list row allows: a time today, else a date. */
function when(ms: number): string {
  const d = new Date(ms)
  return d.toDateString() === new Date().toDateString()
    ? d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })
    : d.toLocaleDateString(undefined, { day: 'numeric', month: 'short' })
}

/**
 * Conversations, newest first: people and groups with what was said last,
 * message requests on top, the public room at the end.
 */
function ChatsList({
  conversations,
  error,
  needle,
  faceOf,
  requests,
  groups,
  room,
  chatOn,
  unread,
  selected,
  myId,
  nameOf,
  onOpen,
  onProfile,
  onNewGroup,
  onCompose,
  onMenu,
}: {
  conversations: Conversation[]
  /** Why the list could not be read: it is not an empty one. */
  error: string | null
  needle: string
  faceOf: (id: string) => (FriendFace & Partial<Pick<Friend, 'online' | 'playing' | 'nickname'>>) | undefined
  requests: FriendFace[]
  /** Group chats, when they are on. */
  groups: GroupView[] | null
  room: boolean
  chatOn: boolean
  unread: Record<string, number>
  selected: string | null
  myId: string | null
  nameOf: (id: string) => string
  onOpen: (key: string) => void
  /** Open a person's profile (their face and name in a row). */
  onProfile: (f: FriendFace) => void
  onNewGroup: () => void
  onCompose: () => void
  /** Right-click on a conversation, at the pointer. */
  onMenu: (key: string, x: number, y: number) => void
}) {
  const { t } = useI18n()
  const ids = useId()
  const menuAt = (key: string) => (e: React.MouseEvent) => {
    e.preventDefault()
    onMenu(key, e.clientX, e.clientY)
  }
  const requestIds = new Set(requests.map((p) => p.id))
  const groupOf = new Map((groups ?? []).map((g) => [groupConversationId(g.id), g]))
  const rows = conversations
    .map((c) => {
      const g = c.peerUserId ? undefined : groupOf.get(c.id)
      const face = c.peerUserId ? faceOf(c.peerUserId) : undefined
      if (c.peerUserId ? !face || requestIds.has(c.peerUserId) : !g) return null
      const name = g ? g.name : friendName(face!)
      return { key: g ? groupTarget(g.id) : c.peerUserId!, name, face, group: g, c, n: unread[g ? c.id : c.peerUserId!] ?? 0 }
    })
    .filter((r): r is NonNullable<typeof r> => r !== null && (!needle || r.name.toLowerCase().includes(needle)))
  // Groups nobody has written in yet still belong in the list.
  const quiet = (groups ?? []).filter((g) => !conversations.some((c) => c.id === groupConversationId(g.id)) && (!needle || g.name.toLowerCase().includes(needle)))
  const row = 'kryo-radius flex w-full items-center gap-2.5 px-2 py-2 text-left text-xs text-foreground transition-colors hover:bg-secondary'
  if (!chatOn) return <div className="p-3" />
  return (
    <div className="grid content-start gap-5 overflow-auto p-3">
      {requests.length > 0 && !needle ? (
        <div className="grid gap-0.5">
          <GroupTitle title={t('friends.page.messageRequests')} count={requests.length} />
          {requests.map((p) => (
            <OpenRow key={p.id} open={() => onOpen(p.id)} onContextMenu={menuAt(p.id)} current={selected === p.id} labelledBy={`${ids}${p.id}`} title={`@${p.username}`} className="gap-2.5 px-2 py-2">
              <ProfileLink username={p.username} onProfile={() => onProfile(p)} className={WHO}>
                <FriendRow f={p} label={friendName(p)} sub={t('friends.chats.wantsToMessage')} nameId={`${ids}${p.id}`} />
              </ProfileLink>
            </OpenRow>
          ))}
        </div>
      ) : null}
      <div className="grid gap-0.5">
        <GroupTitle title={t('friends.chats.messages')} />
        {error ? (
          <p role="alert" className="px-1 text-[11px] text-destructive">{error}</p>
        ) : rows.length === 0 && quiet.length === 0 ? (
          <div className="kryo-radius grid justify-items-start gap-2 border border-dashed border-border px-3 py-2.5 text-[11px] text-muted-foreground">
            {needle ? t('friends.common.nothingMatches') : t('friends.chats.empty')}
            {needle ? null : (
              <Button size="sm" onClick={onCompose}>
                <MessageSquarePlus className="size-3" aria-hidden />
                {t('friends.page.newMessage')}
              </Button>
            )}
          </div>
        ) : null}
        {rows.map((r) => {
          const last = (
            <span className="flex items-center justify-between gap-2">
              <span className={cn('truncate text-[11px]', r.n > 0 ? 'text-foreground' : 'text-muted-foreground')}>{preview(r.c.last, myId, nameOf, !!r.group, t)}</span>
              {r.n ? <Unread n={r.n} /> : null}
            </span>
          )
          const at = <span className="shrink-0 text-[10px] tabular-nums text-muted-foreground">{when(r.c.lastAt)}</span>
          if (r.group || !r.face) {
            return (
              <button key={r.key} type="button" onClick={() => onOpen(r.key)} onContextMenu={menuAt(r.key)} aria-current={selected === r.key ? 'true' : undefined} className={cn(row, selected === r.key && 'bg-secondary')}>
                <span className="kryo-pill grid size-7 shrink-0 place-items-center bg-secondary">
                  <Users className="size-3.5 text-muted-foreground" aria-hidden />
                </span>
                <span className="grid min-w-0 grow">
                  <span className="flex items-baseline justify-between gap-2">
                    <span className={cn('truncate', r.n > 0 && 'font-bold')}>{r.name}</span>
                    {at}
                  </span>
                  {last}
                </span>
              </button>
            )
          }
          const face = r.face
          return (
            <OpenRow key={r.key} open={() => onOpen(r.key)} onContextMenu={menuAt(r.key)} current={selected === r.key} labelledBy={`${ids}${r.key}`} title={`@${face.username}`} className="gap-2.5 px-2 py-2">
              <span className="relative shrink-0">
                <Face url={face.avatarUrl} name={r.name} className="size-7 text-[10px]" />
                {face.playing || face.online ? (
                  <span className={`k-lamp kryo-square absolute -bottom-0.5 -right-0.5 size-2.5 border-2 border-card ${face.playing ? 'bg-primary' : 'bg-success'}`} aria-hidden />
                ) : null}
              </span>
              <span className="grid min-w-0 grow">
                <span className="flex items-baseline justify-between gap-2">
                  {/* The name's link reaches over the face beside it (`after:`), so the two are one link and one stop
                      for the keyboard; the face is drawn in the row's padding plus its own 28px. */}
                  <ProfileLink
                    username={face.username}
                    onProfile={() => onProfile(face)}
                    className={cn('block min-w-0 truncate hover:underline focus-visible:outline-2 focus-visible:outline-primary after:absolute after:inset-y-0 after:left-0 after:w-9', r.n > 0 && 'font-bold')}
                  >
                    <span id={`${ids}${r.key}`}><TeamName username={face.username}>{r.name}</TeamName></span>
                  </ProfileLink>
                  {at}
                </span>
                {last}
              </span>
            </OpenRow>
          )
        })}
        {quiet.map((g) => (
          <button key={g.id} type="button" onClick={() => onOpen(groupTarget(g.id))} onContextMenu={menuAt(groupTarget(g.id))} aria-current={selected === groupTarget(g.id) ? 'true' : undefined} className={cn(row, selected === groupTarget(g.id) && 'bg-secondary')}>
            <span className="kryo-pill grid size-7 shrink-0 place-items-center bg-secondary">
              <Users className="size-3.5 text-muted-foreground" aria-hidden />
            </span>
            <span className="grid min-w-0">
              <span className="truncate">{g.name}</span>
              <span className="text-[11px] text-muted-foreground">{t('friends.chats.peopleSayHi', { count: String(g.members.length) })}</span>
            </span>
          </button>
        ))}
      </div>
      {groups ? (
        <button type="button" className="flex items-center gap-1.5 justify-self-start text-[11px] text-muted-foreground hover:text-foreground" onClick={onNewGroup}>
          <Plus className="size-3" aria-hidden /> {t('friends.chats.newGroupChat')}
        </button>
      ) : null}
      {room ? (
        <button type="button" onClick={() => onOpen('room')} aria-current={selected === 'room' ? 'true' : undefined} className={cn(row, selected === 'room' && 'bg-secondary')}>
          <span className="kryo-pill grid size-7 shrink-0 place-items-center bg-secondary">
            <Globe className="size-3.5 text-muted-foreground" aria-hidden />
          </span>
          <span className="grid min-w-0">
            <span>{t('friends.page.publicRoom')}</span>
            <span className="text-[10px] text-muted-foreground">{t('friends.page.publicRoomSub')}</span>
          </span>
        </button>
      ) : null}
    </div>
  )
}
