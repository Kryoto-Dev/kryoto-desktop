import { useCallback, useEffect, useState } from 'react'
import { Flag, MessageSquare, UserPlus, Users } from '@/ui/pixel-icons'
import { Button, Caption, Card, Check, Dropdown, Label, Matrix, Modal } from '@/ui'
import { catalogApiUrl } from '@/lib/endpoint'
import { accountFetch, friendAction } from '@/lib/friends'
import { errorText } from '@/lib/bridge'
import { useAccount } from '@/hooks/useAccount'
import { RichText } from '@/rich/RichText'
import { RichTextarea } from '@/rich/RichEditor'
import { ProfileLink, TeamName } from '@/ui/TeamName'
import { Face } from '@/ui/Face'
import { agoText, hoursText, sinceText } from '@/lib/players-text'
import { REPORT_REASONS, type ReportReason } from '@/friends/ReportDialog'

/**
 * Playing now, Played and Find players on a game's Library page (suggestion
 * #133), the same three lists as on its kryo.to page (components/playtime/
 * players-here.tsx) and from the same answer, `/api/games/<slug>/players`.
 * kryo.to names only the people it may name to this reader; a guest gets the
 * counts. Signed in, every call goes through the Store's page with the
 * player's session (lib.rs `friend_route_allowed`). Nothing shows while the
 * feature is off for the account (kryo.to answers 404).
 */
export type Player = {
  username: string
  displayName: string | null
  avatarUrl: string | null
  friend: boolean
  since?: string | null
  lastPlayedAt?: string | null
  hours?: number | null
  canMessage: boolean
  canAddFriend: boolean
}
export type LookingPost = {
  id: string
  game: { slug: string; title: string; cover: string | null }
  person: { username: string; displayName: string | null; avatarUrl: string | null }
  note: string | null
  fluxer: string | null
  createdAt: string
  expiresAt: string
  mine: boolean
}
type Data = {
  online: boolean
  signedIn: boolean
  counts: { playingNow: number; players: number }
  playingNow: { people: Player[]; more: number } | null
  played: { people: Player[]; next: string | null } | null
  posts: LookingPost[]
  postCount: number
  mine: { post: LookingPost | null; canPost: boolean; why: string | null } | null
}

/** kryo.to's words before a post goes up (lib/looking.ts `LOOKING_CONSENT`). */
export const LOOKING_CONSENT = 'This posts your name and this game on kryo.to and in our Fluxer.'
export const LOOKING_NOTE_MAX = 140

const playersPath = (slug: string, cursor?: string) =>
  `/api/games/${encodeURIComponent(slug)}/players${cursor ? `?list=played&cursor=${encodeURIComponent(cursor)}` : ''}`

export function PlayersHere({
  slug,
  onWeb,
  onChat,
}: {
  slug: string
  /** Opens a kryo.to page (a path) in the Store view. */
  onWeb: (path: string) => void
  /** Opens a chat with this account on the Friends page (`kryoto://chat/<username>`). */
  onChat?: (username: string) => void
}) {
  const account = useAccount()
  const signedIn = !!account && !account.guest
  const [data, setData] = useState<Data | null>(null)
  const [now, setNow] = useState(0)
  const [more, setMore] = useState(false)
  const [composing, setComposing] = useState(false)
  const [note, setNote] = useState('')
  const [showFluxer, setShowFluxer] = useState(false)
  const [busy, setBusy] = useState(false)
  const [said, setSaid] = useState<{ text: string; bad?: boolean } | null>(null)
  const [reporting, setReporting] = useState<string | null>(null)

  const on = !signedIn || !!account?.looking
  const load = useCallback(async () => {
    if (!on) return setData(null)
    const got = signedIn
      ? await accountFetch({ method: 'GET', path: playersPath(slug) }).catch(() => null)
      : await fetch(await catalogApiUrl(playersPath(slug)), { credentials: 'omit', cache: 'no-store' })
          .then((r) => (r.ok ? r.json() : null))
          .catch(() => null)
    if (!got || typeof got !== 'object' || !('counts' in got)) return setData(null)
    setData(got as Data)
    setNow(Date.now())
  }, [slug, signedIn, on])

  useEffect(() => {
    setData(null)
    setSaid(null)
    setComposing(false)
    void load()
  }, [load])

  /** `done`: what to say once it worked, or how to say it from kryo.to's answer. */
  async function act(run: () => Promise<Record<string, unknown>>, done: string | ((answer: Record<string, unknown>) => string)) {
    setBusy(true)
    setSaid(null)
    try {
      const answer = (await run()) ?? {}
      setSaid({ text: typeof done === 'string' ? done : done(answer) })
      await load()
      return true
    } catch (e) {
      setSaid({ text: errorText(e), bad: true })
      return false
    } finally {
      setBusy(false)
    }
  }

  async function morePlayed() {
    const next = data?.played?.next
    if (!next) return
    setMore(true)
    try {
      const page = (await accountFetch({ method: 'GET', path: playersPath(slug, next) })) as { played?: Data['played'] }
      if (page.played) setData((d) => (d && d.played ? { ...d, played: { people: [...d.played.people, ...page.played!.people], next: page.played!.next } } : d))
    } catch (e) {
      setSaid({ text: errorText(e), bad: true })
    } finally {
      setMore(false)
    }
  }

  const addFriend = (p: Player) =>
    void act(
      () => friendAction({ kind: 'request', username: p.username }),
      (r) => (r.status === 'friends' ? `You and ${p.displayName || p.username} are friends now.` : 'Friend request sent.'),
    )

  const post = async () => {
    const ok = await act(
      () => accountFetch({ method: 'POST', path: `/api/games/${encodeURIComponent(slug)}/looking`, body: { note: note.trim() || undefined, showFluxer } }),
      'Your post is up for two hours.',
    )
    if (ok) {
      setComposing(false)
      setNote('')
    }
  }
  const withdraw = () => void act(() => accountFetch({ method: 'DELETE', path: `/api/games/${encodeURIComponent(slug)}/looking` }), 'Taken down.')

  if (!data) return null
  const { counts } = data

  // A guest learns how many, never who (kryo.to sends no names to guests).
  if (!data.signedIn) {
    if (!counts.playingNow && !counts.players && !data.postCount) return null
    return (
      <Card className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
        <Users className="size-3.5" aria-hidden />
        <span>
          {data.online ? `${counts.playingNow} playing now · ` : ''}
          {counts.players.toLocaleString('en')} {counts.players === 1 ? 'player' : 'players'}
          {data.online && data.postCount ? ` · ${data.postCount} looking to play` : ''}
        </span>
        <span>Sign in to see who.</span>
      </Card>
    )
  }

  const mine = data.mine
  const nameOf = (p: { username: string; displayName: string | null }) => p.displayName || p.username
  const row = (p: Player, detail: string) => (
    <li key={p.username} className="flex flex-wrap items-center gap-x-3 gap-y-1 py-2 text-xs">
      {/* Name and picture are one link to the profile; the buttons sit beside it, never inside. */}
      <ProfileLink username={p.username} onProfile={() => onWeb(`/user/${encodeURIComponent(p.username)}`)} className="flex min-w-0 flex-1 items-center gap-2 hover:underline focus-visible:outline-2 focus-visible:outline-primary">
        <Face url={p.avatarUrl} name={nameOf(p)} className="size-6 text-[10px]" />
        <span className="truncate font-bold text-foreground">
          <TeamName username={p.username}>{nameOf(p)}</TeamName>
        </span>
        {p.friend ? <span className="text-[10px] uppercase tracking-wider text-primary">friend</span> : null}
      </ProfileLink>
      {detail ? <span className="font-mono tabular-nums text-muted-foreground">{detail}</span> : null}
      <span className="flex gap-1.5">
        {p.canMessage && onChat ? (
          <Button size="sm" variant="ghost" aria-label={`Message ${nameOf(p)}`} title={`Message ${nameOf(p)}`} onClick={() => onChat(p.username)}>
            <MessageSquare className="size-3" aria-hidden />
          </Button>
        ) : null}
        {p.canAddFriend ? (
          <Button size="sm" variant="ghost" disabled={busy} aria-label={`Add ${nameOf(p)} as a friend`} title={`Add ${nameOf(p)} as a friend`} onClick={() => addFriend(p)}>
            <UserPlus className="size-3" aria-hidden />
          </Button>
        ) : null}
      </span>
    </li>
  )

  return (
    <Card className="grid gap-4">
      <Label>Players</Label>
      {data.online && data.playingNow ? (
        <div>
          <Caption className="mb-1 flex items-center gap-1.5">
            <Matrix state="connect" className="size-3" /> Playing now · {counts.playingNow}
          </Caption>
          {data.playingNow.people.length ? (
            <ul className="divide-y divide-border border-y border-border">
              {data.playingNow.people.map((p) => row(p, p.since && now ? `for ${sinceText(p.since, now)}` : ''))}
            </ul>
          ) : (
            <p className="text-xs text-muted-foreground">{counts.playingNow ? 'Nobody you can see is playing right now.' : 'Nobody is playing right now.'}</p>
          )}
          {data.playingNow.more ? <p className="mt-1 text-[10px] text-muted-foreground">and {data.playingNow.more} more</p> : null}
        </div>
      ) : null}

      {data.online ? (
        <div>
          <Caption className="mb-1">Looking to play</Caption>
          {data.posts.length ? (
            <ul className="divide-y divide-border border-y border-border">
              {data.posts.map((lp) => (
                <li key={lp.id} className="grid gap-1 py-2 text-xs">
                  <span className="flex flex-wrap items-center gap-x-3 gap-y-1">
                    <ProfileLink username={lp.person.username} onProfile={() => onWeb(`/user/${encodeURIComponent(lp.person.username)}`)} className="flex min-w-0 flex-1 items-center gap-2 hover:underline focus-visible:outline-2 focus-visible:outline-primary">
                      <Face url={lp.person.avatarUrl} name={nameOf(lp.person)} className="size-6 text-[10px]" />
                      <span className="truncate font-bold text-foreground">
                        <TeamName username={lp.person.username}>{nameOf(lp.person)}</TeamName>
                      </span>
                    </ProfileLink>
                    <span className="text-muted-foreground">{now ? agoText(lp.createdAt, now) : ''}</span>
                    {lp.mine ? null : (
                      <span className="flex gap-1.5">
                        {onChat ? (
                          <Button size="sm" variant="ghost" aria-label="Message on Kryoto" title="Message on Kryoto" onClick={() => onChat(lp.person.username)}>
                            <MessageSquare className="size-3" aria-hidden />
                          </Button>
                        ) : null}
                        <Button size="sm" variant="ghost" aria-label="Report this post" title="Report this post" onClick={() => setReporting(lp.id)}>
                          <Flag className="size-3" aria-hidden />
                        </Button>
                      </span>
                    )}
                  </span>
                  {lp.note ? <RichText text={lp.note} className="block break-words text-foreground" /> : null}
                  {lp.fluxer ? <span className="text-[10px] text-muted-foreground">Fluxer: {lp.fluxer}</span> : null}
                </li>
              ))}
            </ul>
          ) : (
            <p className="text-xs text-muted-foreground">Nobody is looking for players right now.</p>
          )}

          {mine?.post && mine.post.game.slug === slug ? (
            <p className="mt-2 flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
              Your post is up until {new Date(mine.post.expiresAt).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}.
              <Button size="sm" variant="ghost" disabled={busy} onClick={withdraw}>
                Take it down
              </Button>
            </p>
          ) : composing ? (
            <div className="kryo-radius mt-2 grid gap-2 border border-border p-3 text-xs">
              <Caption>Note (optional)</Caption>
              <RichTextarea value={note} onValueChange={setNote} maxLength={LOOKING_NOTE_MAX} rows={1} placeholder="Need two more for a run tonight" aria-label="Note" className="kryo-radius block w-full resize-none border border-border bg-background px-3 py-2 text-sm text-foreground outline-none focus:border-foreground" />
              <Check checked={showFluxer} onChange={setShowFluxer} label="Show my Fluxer name, when my Fluxer is linked to kryo.to" />
              <p className="text-muted-foreground">{LOOKING_CONSENT} It comes down by itself after two hours.</p>
              <span className="flex flex-wrap gap-2">
                <Button size="sm" variant="primary" busy={busy} onClick={() => void post()}>
                  Post it
                </Button>
                <Button size="sm" variant="ghost" onClick={() => setComposing(false)}>
                  Cancel
                </Button>
              </span>
            </div>
          ) : mine?.canPost ? (
            <div className="mt-2 flex flex-wrap items-center gap-2 text-xs">
              <Button size="sm" variant="primary" onClick={() => setComposing(true)}>
                <Users className="size-3" aria-hidden /> Find players
              </Button>
              {mine.post ? <span className="text-muted-foreground">This takes down your post on {mine.post.game.title}.</span> : null}
            </div>
          ) : mine?.why ? (
            <p className="mt-2 text-xs text-muted-foreground">{mine.why}</p>
          ) : null}
        </div>
      ) : null}

      {data.played?.people.length ? (
        <div>
          <Caption className="mb-1">Played · {counts.players.toLocaleString('en')}</Caption>
          <ul className="divide-y divide-border border-y border-border">
            {data.played.people.map((p) => row(p, `${p.hours != null ? hoursText(p.hours) : ''}${p.lastPlayedAt && now ? `, ${agoText(p.lastPlayedAt, now)}` : ''}`))}
          </ul>
          {data.played.next ? (
            <Button size="sm" variant="ghost" className="mt-2 w-fit" busy={more} onClick={() => void morePlayed()}>
              Show more
            </Button>
          ) : null}
        </div>
      ) : null}

      {said ? <p className={said.bad ? 'text-[11px] text-destructive' : 'text-[11px] text-muted-foreground'}>{said.text}</p> : null}

      <p className="text-[10px] text-muted-foreground">
        Who shows here is up to each player:{' '}
        <button type="button" className="text-foreground underline-offset-2 hover:underline" onClick={() => onWeb('/friends#privacy')}>
          Show me to others playing the same game
        </button>
        , in Settings, General, or on kryo.to&apos;s Friends page.
      </p>

      {reporting ? <ReportPost id={reporting} onClose={() => setReporting(null)} onDone={() => { setReporting(null); setSaid({ text: 'Report sent. Staff will look at it.' }) }} /> : null}
    </Card>
  )
}

type SameGameTo = 'everyone' | 'friends' | 'nobody'
const SAME_GAME: { value: SameGameTo; label: string }[] = [
  { value: 'everyone', label: 'Everyone' },
  { value: 'friends', label: 'Friends' },
  { value: 'nobody', label: 'Nobody' },
]

/**
 * "Show me to others playing the same game", in Settings beside what the app
 * shares: kryo.to's own setting (`sameGameTo` of `/api/privacy/social`, the
 * Friends page's Privacy), read and saved through the Store's page.
 */
export function SameGameSetting() {
  const [value, setValue] = useState<SameGameTo | null>(null)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    let live = true
    accountFetch({ method: 'GET', path: '/api/privacy/social' })
      .then((r) => {
        const v = (r.privacy as { sameGameTo?: unknown } | undefined)?.sameGameTo
        if (live) setValue(SAME_GAME.some((o) => o.value === v) ? (v as SameGameTo) : 'everyone')
      })
      .catch((e: unknown) => live && setError(errorText(e)))
    return () => {
      live = false
    }
  }, [])
  async function pick(next: SameGameTo) {
    const before = value
    setValue(next)
    setError(null)
    try {
      await accountFetch({ method: 'PUT', path: '/api/privacy/social', body: { sameGameTo: next } })
    } catch (e) {
      setValue(before)
      setError(errorText(e))
    }
  }
  return (
    <div className="grid gap-2">
      {/* kryo.to's Friends page draws this same setting as a drop-down. */}
      {value ? <Dropdown label="Show me to others playing the same game" value={value} options={SAME_GAME} onChange={(v) => void pick(v as SameGameTo)} /> : null}
      {error ? <p className="text-[11px] text-destructive">{error}</p> : null}
    </div>
  )
}

/** Reporting a Find players post: it becomes a support ticket, like a comment report. */
function ReportPost({ id, onClose, onDone }: { id: string; onClose: () => void; onDone: () => void }) {
  const [reason, setReason] = useState<ReportReason>('spam')
  const [note, setNote] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const send = async () => {
    setBusy(true)
    setError(null)
    try {
      await accountFetch({ method: 'POST', path: `/api/looking/${id}/report`, body: { reason, note: note.trim() || undefined } })
      onDone()
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <Modal
      title="Report this post"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="danger" busy={busy} onClick={() => void send()}>
            Send report
          </Button>
        </>
      }
    >
      <p className="text-xs text-muted-foreground">It goes to Kryoto staff as a support ticket. Whoever posted it is not told.</p>
      <div className="grid gap-1.5">
        <Caption>Why</Caption>
        <Dropdown value={reason} onChange={setReason} options={[...REPORT_REASONS]} label="Reason" />
      </div>
      <RichTextarea value={note} onValueChange={setNote} maxLength={500} rows={2} placeholder="Anything staff should know (optional)" aria-label="Note for staff" className="kryo-radius block w-full resize-none border border-border bg-background px-3 py-2 text-sm text-foreground outline-none focus:border-foreground" />
      {error ? <p className="text-[11px] text-destructive">{error}</p> : null}
    </Modal>
  )
}
