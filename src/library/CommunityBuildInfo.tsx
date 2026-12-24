import { useT } from '@/i18n'
import { Info } from '@/ui/pixel-icons'

/**
 * What a community update is, under its release in the builds list. The words
 * are Kryoto Mobile's messages (mobile.game.community.*), a copy of kryo.to's
 * lib/community-update-rules.ts (COMMUNITY_BUILD_EXPLAINER),
 * and the release rules Desktop checks before offering one are in
 * crates/kryoto-repair/src/community.rs; change them together. It opens in
 * place, under the row: no dialog.
 */

export function isCommunityRelease(release: { label?: string | null }): boolean {
  return (release.label ?? '').trim().toLowerCase() === 'community update'
}

export function CommunityBuildInfo() {
  const t = useT()
  const short = t('mobile.game.community.short')
  return (
    <details className="group">
      <summary
        title={short}
        className="inline-flex cursor-pointer list-none items-center gap-1.5 text-[11px] text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary group-open:text-foreground [&::-webkit-details-marker]:hidden"
      >
        <Info className="size-3.5 shrink-0" aria-hidden />
        {t('mobile.game.whatIsACommunityUpdate')}
      </summary>
      <div className="mt-1.5 grid gap-1.5 text-[11px] leading-relaxed text-muted-foreground">
        <p className="text-foreground">{short}</p>
        <ul className="grid list-disc gap-1 pl-4">
          {['optIn', 'checked', 'staff'].map((point) => (
            <li key={point}>{t(`mobile.game.community.${point}`)}</li>
          ))}
        </ul>
        <p>
          {t('mobile.game.community.verified')} {t('mobile.game.community.unverified')}
        </p>
      </div>
    </details>
  )
}
