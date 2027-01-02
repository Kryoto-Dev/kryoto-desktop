/**
 * The web chat's answers to the calls the shared chat UI makes (the same
 * command names Kryoto Desktop's Rust side implements), and the events it
 * listens for. Registered with `useWebBackend` in main.tsx.
 */

import type { Backend } from '@/lib/bridge'
import { api, GATEWAY_HTTP, saveFile } from './api'
import { parseTarget, WebChat, type ChatStatus, type Person } from './engine'
import { Store } from './store'
import { EMBEDDED, sitePermission } from './embed'
import { FRIENDS_EVERY_MS, friendsNext } from './friends-poll'

type Handler = (payload: unknown) => void

/**
 * `onRemoved`: for an app around chat with a sign-in of its own (Kryoto Mobile).
 * Removing chat leaves that sign-in alone, and this runs in place of `onSignedOut`.
 */
/** The gateway's own HTTP routes, with the account's session token. */
async function gatewayHttp(token: string, method: 'GET' | 'DELETE', path: string): Promise<unknown> {
  const r = await fetch(`${GATEWAY_HTTP}${path}`, { method, headers: { authorization: `Bearer ${token}` } }).catch(() => null)
  if (!r) throw new Error('Could not reach the chat server. Check your connection.')
  if (r.status === 401) throw new Error('Sign in again.')
  if (r.status === 404) throw new Error('That device is not on your account any more.')
  if (!r.ok) throw new Error(`The chat server answered ${r.status}. Try again in a moment.`)
  return r.status === 204 ? undefined : r.json()
}

export function createBackend(token: string, userId: string, onSignedOut: () => void, onRemoved?: () => void) {
  const listeners = new Map<string, Set<Handler>>()
  const emit = (event: string, payload: unknown) => listeners.get(event)?.forEach((fn) => fn(payload))
  let chat: WebChat | null = null
  let status: ChatStatus = { state: 'connecting' }
  const ready = (async () => {
    const store = await Store.open()
    chat = await WebChat.open(store, token, userId, (e, p) => {
      if (e === 'chat-status') status = p as ChatStatus
      emit(e, p)
    })
    chat.run()
    return chat
  })().catch((e: unknown) => {
    status = { state: 'unavailable', reason: e instanceof Error ? e.message : String(e) }
    emit('chat-status', status)
    return null
  })

  const need = async (): Promise<WebChat> => {
    const c = await ready
    if (!c) throw new Error('Chat is not on.')
    return c
  }

  // The friends list, like the Store page reports it on the desktop. Asked
  // every half minute while kryo.to answers. kryo.to refuses it to an account
  // in Anonymous mode (403) or one the feature is not on for (404): then not
  // again for half an hour, or until the list is asked for (a friends action,
  // the account refreshed, which is what leaving Anonymous mode does). Asked
  // every 30 s regardless, those refusals were 74,402 in a week (2026-11-21).
  // Other errors back off, 1 to 15 minutes.
  let friendsTimer: number | undefined
  let friendsWait = 0
  /** Chat was removed here: nothing is asked again. */
  let stopped = false
  const later = (ms: number) => {
    window.clearTimeout(friendsTimer)
    if (!stopped) friendsTimer = window.setTimeout(() => void refreshFriends(), ms)
  }
  const refreshFriends = async () => {
    window.clearTimeout(friendsTimer)
    try {
      const [f, h] = await Promise.all([
        api<Record<string, any>>(token, 'GET', '/api/friends'),
        api<{ usernames: string[] }>(token, 'GET', '/api/blocks/hidden').catch(() => ({ usernames: [] })),
      ])
      const face = (p: any) => ({ id: p.id, username: p.username, displayName: p.displayName ?? null, avatarUrl: p.avatarUrl ?? null, supporter: !!p.supporter, rank: typeof p.rank === 'string' ? p.rank : null })
      emit('friends-state', {
        hidden: (h.usernames ?? []).map(String),
        friends: (f.friends ?? []).map((p: any) => ({ ...face(p), favourite: !!p.favourite, nickname: p.nickname ?? null, muted: !!p.muted, online: !!p.online, playing: p.playing ?? null })),
        incoming: (f.incoming ?? []).map((p: any) => ({ ...face(p), requestId: p.requestId })),
        outgoing: (f.outgoing ?? []).length,
        sent: (f.outgoing ?? []).map((p: any) => ({ ...face(p), requestId: p.requestId })),
        messageRequests: {
          incoming: (f.messageRequests?.incoming ?? []).map(face),
          outgoing: (f.messageRequests?.outgoing ?? []).map(face),
          accepted: (f.messageRequests?.accepted ?? []).map(face),
        },
      })
      friendsWait = 0
      later(document.hidden ? FRIENDS_EVERY_MS * 4 : FRIENDS_EVERY_MS)
    } catch (e) {
      const status = e instanceof Error && 'status' in e ? (e as { status: number }).status : 0
      if (status === 401) return onSignedOut()
      const next = friendsNext(status, friendsWait)
      friendsWait = next.wait
      later(next.delay)
    }
  }
  void refreshFriends()

  const pickFile = (): Promise<File | null> =>
    new Promise((resolve) => {
      const input = document.createElement('input')
      input.type = 'file'
      input.onchange = () => resolve(input.files?.[0] ?? null)
      input.addEventListener('cancel', () => resolve(null))
      input.click()
    })

  const handlers: Record<string, (a: Record<string, any>) => unknown> = {
    chat_status: () => status,
    chat_enable: async () => {
      if (typeof Notification !== 'undefined' && Notification.permission === 'default') void Notification.requestPermission()
      const c = await need()
      c.run()
      return c.status
    },
    chat_unlock: () => status,
    chat_remove_device: async () => {
      const c = await ready
      // Chat that never opened here (another account's, still stored) has nothing to sign out of.
      if (c) await c.removeDevice(!onRemoved)
      else await Store.wipe()
      window.clearTimeout(friendsTimer)
      stopped = true
      ;(onRemoved ?? onSignedOut)()
    },
    // Without a chat device: a browser or phone turned away at the limit makes room with these.
    chat_account_devices: () => gatewayHttp(token, 'GET', '/v1/devices'),
    chat_account_device_remove: (a) => gatewayHttp(token, 'DELETE', `/v1/devices/${encodeURIComponent(String(a.id))}`),
    chat_set_context: async (a) => {
      const c = await need()
      c.people = new Map((a.people as Person[]).map((p) => [p.id, p]))
      c.meSupporter = !!a.meSupporter
    },
    chat_conversations: async () => (await need()).conversations(),
    chat_messages: async (a) => (await need()).messages(parseTarget(a.peer), a.before ?? null),
    chat_send: async (a) => (await need()).sendText(parseTarget(a.peer), a.text, a.replyTo ?? null),
    chat_send_gif: async (a) => (await need()).sendGif(parseTarget(a.peer), a.gif),
    chat_send_invite: async (a) => (await need()).sendInvite(parseTarget(a.peer), a.invite),
    // No await before the picker: it must open inside the click.
    chat_send_file: (a) =>
      pickFile().then(async (f) => (f ? (await need()).sendFile(parseTarget(a.peer), f) : null)),
    chat_file_save: async (a) => {
      const f = await (await need()).fetchFile(a.msg)
      return (await saveFile(f.name, f.bytes as BlobPart, f.mime)) ? f.name : null
    },
    chat_file_preview: async (a) => {
      const f = await (await need()).fetchFile(a.msg)
      if (!f.mime.startsWith('image/')) throw new Error('No preview for this file.')
      return URL.createObjectURL(new Blob([f.bytes as BlobPart], { type: f.mime }))
    },
    chat_edit: async (a) => (await need()).edit(a.msg, a.text),
    chat_delete: async (a) => (await need()).remove(a.msg),
    chat_react: async (a) => (await need()).react(a.msg, a.emoji, a.remove),
    chat_typing: async (a) => (await need()).typing(parseTarget(a.peer), a.active).catch(() => {}),
    chat_mark_read: async (a) => (await need()).markRead(parseTarget(a.peer)),
    chat_settings_get: async () => (await need()).settings(),
    chat_settings_set: async (a) => (await need()).setSettings(a.settings),
    chat_gif_search: (a) => api(token, 'GET', `/api/gifs/search?q=${encodeURIComponent(a.query ?? '')}`),
    chat_message_request: (a) => api(token, 'POST', '/api/chat/message-requests', { username: a.username }),
    chat_message_request_respond: (a) => api(token, 'POST', `/api/chat/message-requests/${encodeURIComponent(a.user)}`, { action: a.accept ? 'accept' : 'decline' }),
    chat_people: (a) => api(token, 'GET', `/api/chat/people?ids=${(a.ids as string[]).join(',')}`),
    chat_mention_search: (a) => api(token, 'GET', `/api/mentions?q=${encodeURIComponent(String(a.query ?? '').slice(0, 32))}`),
    chat_mention_lookup: (a) => api(token, 'GET', `/api/mentions?ids=${(a.ids as string[]).slice(0, 64).join(',')}`),
    chat_mention_notify: (a) => api(token, 'POST', '/api/chat/mentions', { ids: a.ids, message: a.message, group: !!a.group }),
    chat_verify_info: async (a) => (await need()).verifyInfo(a.peer),
    chat_verify_mark: async (a) => (await need()).verifyMark(a.peer, a.verified),
    chat_identity_ack: async (a) => (await need()).identityAck(a.peer),
    chat_backup_status: async () => (await need()).backupStatus(),
    // Inside kryo.to: the site's own notifications, while kryo.to is open.
    chat_push_state: async () => {
      if (!EMBEDDED) return (await need()).pushState()
      const permission = await sitePermission(false)
      return { supported: permission !== 'unsupported', permission, on: permission === 'granted', embedded: true }
    },
    chat_push_enable: async () => {
      if (!EMBEDDED) return (await need()).pushEnable()
      if ((await sitePermission(true)) !== 'granted') throw new Error("Notifications are blocked for kryo.to. Allow them in the browser's site settings.")
    },
    chat_push_disable: async () => (EMBEDDED ? undefined : (await need()).pushDisable()),
    chat_call_log: async (a) => (await need()).callLog(a.peer, a.callId, a.answered, a.seconds),
    chat_active: async () => (await need()).active().catch(() => {}),
    chat_backup_create: async () => (await need()).backupCreate(),
    chat_backup_delete: async () => (await need()).backupDelete(),
    chat_devices: async () => (await need()).myDevices(),
    chat_device_revoke: async (a) => (await need()).revokeDevice(a.device),
    chat_restore: async (a) => (await need()).restore(a.code),
    chat_history: async () => (await need()).historyState(),
    chat_history_answer: async (a) => (await need()).historyAnswer(String(a.transferId), !!a.send),
    chat_history_dismiss: async (a) => (await need()).historyDismiss(String(a.transferId)),
    chat_history_ask_again: async () => (await need()).historyAskAgain(),
    chat_reset_identity: async () => (await need()).resetIdentity(),
    chat_groups: async () => (await need()).groupList(),
    chat_group_create: async (a) => (await need()).groupCreate(a.name, a.members),
    chat_group_rename: async (a) => (await need()).groupRename(a.group, a.name),
    chat_group_add: async (a) => (await need()).groupAdd(a.group, a.members),
    chat_group_remove: async (a) => (await need()).groupRemove(a.group, a.user),
    chat_report: async (a) => {
      const r = a.report
      const messages = await (await need()).reportMessages(r.peer, r.msgs, r.conversation ?? null)
      if (messages.length === 0) throw new Error('Those messages are not in this browser.')
      return api(token, 'POST', '/api/chat/reports', { userId: r.peer, reason: r.reason, note: r.note ?? '', messages, block: !!r.block })
    },
    chat_export_history: async () => {
      const name = 'kryoto-chat-history.json'
      return (await saveFile(name, JSON.stringify(await (await need()).exportHistory(), null, 2), 'application/json')) ? name : null
    },
    chat_call_signal: async (a) => (await need()).sendCall(a.peer, a.callId, a.kind, a.payload),
    chat_ice_servers: () => api(token, 'GET', '/api/chat/ice'),
    online_lobby: () => null,
    room_list: (a) => {
      // `since` is kryo.to's clock from the last read: with it the answer also says what was edited, reacted to or removed.
      const query = new URLSearchParams()
      if (a.after) query.set('after', String(a.after))
      if (a.since) query.set('since', String(a.since))
      const q = query.toString()
      return api(token, 'GET', q ? `/api/chat/room?${q}` : '/api/chat/room')
    },
    room_post: (a) => api(token, 'POST', '/api/chat/room', { text: a.text, replyTo: a.replyTo ?? null }),
    room_delete: (a) => api(token, 'DELETE', `/api/chat/room/${encodeURIComponent(a.id)}`),
    room_edit: (a) => api(token, 'PATCH', `/api/chat/room/${encodeURIComponent(a.id)}`, { text: a.text }),
    room_react: (a) => api(token, 'POST', `/api/chat/room/${encodeURIComponent(a.id)}/reactions`, { emoji: a.emoji, on: a.on !== false }),
    store_refresh_account: () => refreshFriends(),
    // The friends list's own actions (src/lib/friends.ts builds the route).
    friends_fetch: async (a) => {
      const r = await api<Record<string, unknown>>(token, String(a.method), String(a.path), a.body ?? undefined)
      void refreshFriends()
      return r
    },
  }

  const backend: Backend = {
    call: async (command, args) => {
      const h = handlers[command]
      if (!h) throw new Error(`${command} is not available in the web chat.`)
      return h(args)
    },
    on: (event, handler) => {
      if (!listeners.has(event)) listeners.set(event, new Set())
      listeners.get(event)!.add(handler)
      return () => listeners.get(event)?.delete(handler)
    },
  }
  return backend
}
