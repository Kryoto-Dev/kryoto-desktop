import { useMemo, useState } from 'react'
import { useI18n } from '@/i18n'
import { ProfileLink, TeamName } from '@/ui/TeamName'
import { Crown, LogOut, Shield, UserMinus } from '@/ui/pixel-icons'
import { errorText } from '@/lib/bridge'
import { chatGroupAdd, chatGroupCreate, chatGroupRemove, chatGroupRename, here, type GroupView } from '@/lib/chat'
import { friendName, type FriendFace } from '@/hooks/useFriends'
import { Button, Caption, Check, inputCls, Modal } from '@/ui'

/** Up to 32 people in a group, you included. */
const MAX_GROUP = 32

function PickFriends({
  friends,
  picked,
  onToggle,
  exclude = [],
}: {
  friends: (FriendFace & { nickname?: string | null })[]
  picked: Set<string>
  onToggle: (id: string) => void
  exclude?: string[]
}) {
  const { t } = useI18n()
  const [q, setQ] = useState('')
  const list = useMemo(() => {
    const n = q.trim().toLowerCase()
    return friends
      .filter((f) => !exclude.includes(f.id))
      .filter((f) => !n || [f.nickname, f.displayName, f.username].some((v) => v?.toLowerCase().includes(n)))
  }, [friends, q, exclude])
  return (
    <div className="grid gap-2">
      <input value={q} onChange={(e) => setQ(e.target.value)} placeholder={t('friends.common.searchFriends')} aria-label={t('friends.common.searchFriends')} className={inputCls} />
      <ul className="kryo-radius grid max-h-60 gap-1 overflow-auto border border-border p-2">
        {list.length === 0 ? <li className="p-2 text-xs text-muted-foreground">{t('friends.group.nobodyToAdd')}</li> : null}
        {list.map((f) => (
          // The whole row ticks the box; the name on it is a link of its own, not one inside the box.
          <li key={f.id} className="relative flex items-center gap-2.5 [&>.k-check]:shrink-0 [&>.k-check]:before:absolute [&>.k-check]:before:inset-0 [&>.k-check]:before:content-['']">
            <Check checked={picked.has(f.id)} onChange={() => onToggle(f.id)} label={<span className="sr-only">{friendName(f)}</span>} />
            <ProfileLink username={f.username} className="relative min-w-0 truncate text-sm hover:underline focus-visible:outline-2 focus-visible:outline-primary"><TeamName username={f.username}>{friendName(f)}</TeamName></ProfileLink>
          </li>
        ))}
      </ul>
    </div>
  )
}

/** Start a group: a name and some friends. */
export function GroupCreateDialog({
  friends,
  onClose,
  onCreated,
}: {
  friends: (FriendFace & { nickname?: string | null })[]
  onClose: () => void
  onCreated: (g: GroupView) => void
}) {
  const { t } = useI18n()
  const [name, setName] = useState('')
  const [picked, setPicked] = useState<Set<string>>(new Set())
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const toggle = (id: string) =>
    setPicked((s) => {
      const n = new Set(s)
      if (n.has(id)) n.delete(id)
      else if (n.size < MAX_GROUP - 1) n.add(id)
      return n
    })
  const create = async () => {
    setBusy(true)
    setError(null)
    try {
      onCreated(await chatGroupCreate(name.trim(), [...picked]))
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <Modal
      title={t('friends.group.newGroup')}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>{t('friends.common.cancel')}</Button>
          <Button variant="primary" disabled={busy || !name.trim() || picked.size === 0} onClick={() => create()}>
            {t('friends.group.create')}
          </Button>
        </>
      }
    >
      <input
        autoFocus
        value={name}
        onChange={(e) => setName(e.target.value.slice(0, 64))}
        placeholder={t('friends.group.groupName')}
        aria-label={t('friends.group.groupName')}
        className={inputCls}
      />
      <Caption>{t('friends.group.who', { count: String(picked.size + 1), max: String(MAX_GROUP) })}</Caption>
      <PickFriends friends={friends} picked={picked} onToggle={toggle} />
      <p className="text-[11px] text-muted-foreground">
        {t('friends.group.encryptedNote')}
      </p>
      {error ? <p className="text-xs text-destructive">{error}</p> : null}
    </Modal>
  )
}

/** Who is in a group; rename, add, remove (owner and admins), leave. */
export function GroupMembersDialog({
  group,
  myId,
  friends,
  nameOf,
  usernameOf = () => null,
  onClose,
  onLeft,
}: {
  group: GroupView
  myId: string
  friends: (FriendFace & { nickname?: string | null })[]
  nameOf: (id: string) => string
  usernameOf?: (id: string) => string | null
  onClose: () => void
  onLeft: () => void
}) {
  const { t } = useI18n()
  const canManage = group.myRole === 'owner' || group.myRole === 'admin'
  const [name, setName] = useState(group.name)
  const [adding, setAdding] = useState(false)
  const [picked, setPicked] = useState<Set<string>>(new Set())
  const [leaving, setLeaving] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const act = async (work: () => Promise<unknown>, after?: () => void) => {
    setBusy(true)
    setError(null)
    try {
      await work()
      after?.()
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }
  const roleIcon = (role: string) =>
    role === 'owner' ? <Crown className="size-3 text-primary" aria-label={t('friends.group.owner')} /> : role === 'admin' ? <Shield className="size-3" aria-label={t('friends.group.admin')} /> : null

  if (leaving) {
    return (
      <Modal
        title={t('friends.group.leaveTitle', { name: group.name })}
        onClose={() => setLeaving(false)}
        footer={
          <>
            <Button onClick={() => setLeaving(false)}>{t('friends.common.cancel')}</Button>
            <Button variant="danger" disabled={busy} onClick={() => act(() => chatGroupRemove(group.id, myId), onLeft)}>
              {t('friends.group.leave')}
            </Button>
          </>
        }
      >
        <p className="text-sm text-foreground">{t('friends.group.leaveNote', { here: here() })}</p>
        {error ? <p className="text-xs text-destructive">{error}</p> : null}
      </Modal>
    )
  }

  return (
    <Modal title={group.name} onClose={onClose}>
      {canManage ? (
        <div className="flex gap-2">
          <input value={name} onChange={(e) => setName(e.target.value.slice(0, 64))} aria-label={t('friends.group.groupName')} className={inputCls} />
          <Button size="sm" disabled={busy || !name.trim() || name.trim() === group.name} onClick={() => act(() => chatGroupRename(group.id, name.trim()))}>
            {t('friends.group.rename')}
          </Button>
        </div>
      ) : null}
      <Caption>{t('friends.group.members', { count: String(group.members.length) })}</Caption>
      <ul className="grid gap-1">
        {group.members.map((m) => (
          <li key={m.userId} className="kryo-radius flex items-center justify-between gap-2 border border-border px-3 py-1.5 text-xs text-foreground">
            <span className="flex min-w-0 items-center gap-2">
              <ProfileLink username={m.userId === myId ? null : usernameOf(m.userId)} className="truncate hover:underline focus-visible:outline-2 focus-visible:outline-primary"><TeamName username={m.userId === myId ? null : usernameOf(m.userId)}>{m.userId === myId ? t('friends.common.you') : nameOf(m.userId)}</TeamName></ProfileLink>
              {roleIcon(m.role)}
            </span>
            {canManage && m.userId !== myId && (group.myRole === 'owner' || m.role === 'member') ? (
              <Button size="sm" variant="danger" disabled={busy} onClick={() => act(() => chatGroupRemove(group.id, m.userId))} aria-label={t('friends.group.remove', { name: nameOf(m.userId) })}>
                <UserMinus className="size-3" aria-hidden />
              </Button>
            ) : null}
          </li>
        ))}
      </ul>
      {canManage ? (
        adding ? (
          <div className="grid gap-2">
            <PickFriends
              friends={friends}
              picked={picked}
              exclude={group.members.map((m) => m.userId)}
              onToggle={(id) =>
                setPicked((s) => {
                  const n = new Set(s)
                  if (n.has(id)) n.delete(id)
                  else if (group.members.length + n.size < MAX_GROUP) n.add(id)
                  return n
                })
              }
            />
            <div className="flex gap-2">
              <Button size="sm" onClick={() => setAdding(false)}>
                {t('friends.common.cancel')}
              </Button>
              <Button
                size="sm"
                variant="primary"
                disabled={busy || picked.size === 0}
                onClick={() =>
                  void act(
                    () => chatGroupAdd(group.id, [...picked]),
                    () => {
                      setPicked(new Set())
                      setAdding(false)
                    },
                  )
                }
              >
                {t('friends.group.add', { count: picked.size ? String(picked.size) : '' })}
              </Button>
            </div>
          </div>
        ) : (
          <div>
            <Button size="sm" onClick={() => setAdding(true)} disabled={group.members.length >= MAX_GROUP}>
              {t('friends.group.addFriends')}
            </Button>
          </div>
        )
      ) : null}
      {error ? <p className="text-xs text-destructive">{error}</p> : null}
      <div className="border-t border-border pt-3">
        <Button size="sm" variant="danger" onClick={() => setLeaving(true)}>
          <LogOut className="size-3" aria-hidden /> {t('friends.group.leaveGroup')}
        </Button>
      </div>
    </Modal>
  )
}
