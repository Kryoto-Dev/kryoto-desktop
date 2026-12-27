import { useEffect, useMemo, useState } from 'react'
import { AsciiBar, Button, Card, Label } from '@/ui'
import { Face } from '@/ui/Face'
import { ProfileLink, TeamName } from '@/ui/TeamName'
import { RichText } from '@/rich/RichText'
import { RichTextarea } from '@/rich/RichEditor'
import { WriteupMarks } from '@/library/Writeups'
import { copyShard, type GameShard } from '@/lib/node-catalog'
import { authorProfile, copyPeople, copyThread, shardAnswer, type CopyComment } from '@/lib/node-copy'
import type { MentionIdentity } from '@/rich/mentions'
import { takenLabel } from '@/lib/screenshots'
import { useT } from '@/i18n'

/**
 * A game's write-ups and comments while kryo.to cannot be reached, from the
 * Kryoto Nodes' copy (lib/node-catalog.ts): read-only, under the game's page
 * in the Library (CatalogGamePage). Words through the shared renderer, with
 * mentions as the site resolved them; a named writer opens their profile,
 * an anonymous or deleted one is plain text. Posting waits for kryo.to, and
 * the box says so.
 */
export function CopyThread({ slug, onWeb }: { slug: string; onWeb?: (path: string) => void }) {
  const t = useT()
  const [shard, setShard] = useState<GameShard | null | undefined>(undefined)
  useEffect(() => {
    let live = true
    setShard(undefined)
    void copyShard(slug).then((s) => live && setShard(s))
    return () => {
      live = false
    }
  }, [slug])
  const people = useMemo(() => copyPeople(shard?.mentions), [shard])
  if (shard === null) return null
  const writeups = copyThread(shardAnswer(shard ?? null, '/writeups'), 'writeups')
  const comments = copyThread(shardAnswer(shard ?? null, '/comments'), 'comments')

  return (
    <>
      {writeups.length ? (
        <Card className="grid gap-4">
          <Label>{t('mobile.game.writeups')}</Label>
          {writeups.map((w) => (
            <Entry key={w.id} c={w} people={people} onWeb={onWeb} />
          ))}
        </Card>
      ) : null}
      <Card className="grid gap-4">
        <Label>{t('mobile.game.comments')}</Label>
        {/* Where a comment would be written: there, but closed until kryo.to answers. */}
        <div className="grid gap-2">
          <RichTextarea
            value=""
            onValueChange={() => {}}
            disabled
            rows={2}
            placeholder={t('mobile.game.addAComment')}
            aria-label={t('mobile.game.addAComment')}
            className="kryo-radius block w-full resize-none border border-border bg-background px-3 py-2 text-sm text-foreground outline-none disabled:opacity-60"
          />
          <div className="flex flex-wrap items-center gap-3">
            <Button size="sm" variant="primary" disabled>
              {t('mobile.game.post')}
            </Button>
            <span className="text-[11px] text-muted-foreground">{t('shell.copy.postingWaits')}</span>
          </div>
        </div>
        {shard === undefined ? (
          <AsciiBar fraction={null} cells={16} showPct={false} className="text-muted-foreground" />
        ) : comments.length ? (
          comments.map((c) => <Entry key={c.id} c={c} people={people} onWeb={onWeb} />)
        ) : (
          <p className="text-xs text-muted-foreground">{t('mobile.game.noCommentsYet')}</p>
        )}
      </Card>
    </>
  )
}

function Entry({ c, people, onWeb, reply = false }: { c: CopyComment; people: (id: string) => MentionIdentity | null; onWeb?: (path: string) => void; reply?: boolean }) {
  const t = useT()
  const username = authorProfile(c.author)
  const name = (username ? c.author.displayName || username : c.author.displayName) || t('game.writeups.anonymous')
  const when = Date.parse(c.createdAt)
  return (
    <article className={reply ? 'grid gap-1.5 border-l border-border pl-3' : 'grid gap-1.5'}>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-muted-foreground">
        {/* Name and picture share one link to the profile; anonymous and deleted writers have neither. */}
        <ProfileLink
          username={username}
          onProfile={username && onWeb ? () => onWeb(`/user/${encodeURIComponent(username)}`) : undefined}
          className="inline-flex items-center gap-2 font-bold text-foreground hover:underline focus-visible:underline"
        >
          <Face url={username ? (c.author.avatarUrl ?? null) : null} name={name} className="size-5 text-[10px]" />
          <TeamName username={username}>{name}</TeamName>
        </ProfileLink>
        <WriteupMarks writeup={c.writeup} />
        {Number.isFinite(when) ? <span>{takenLabel(Math.floor(when / 1000))}</span> : null}
      </div>
      {c.deleted ? (
        <p className="m-0 text-xs italic text-muted-foreground">{t('mobile.game.removedName')}</p>
      ) : (
        <div className="break-words text-sm leading-relaxed text-foreground/90">
          <RichText text={c.body} people={people} />
        </div>
      )}
      {c.replies.length ? (
        <div className="grid gap-3 pt-1">
          {c.replies.map((r) => (
            <Entry key={r.id} c={r} people={people} onWeb={onWeb} reply />
          ))}
        </div>
      ) : null}
    </article>
  )
}
