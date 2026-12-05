import { Info } from '@/ui/pixel-icons'
import { useT } from '@/i18n'

/**
 * What a community update is, under its release in the builds list. The words
 * are a copy of kryo.to's lib/community-update-rules.ts (COMMUNITY_BUILD_EXPLAINER),
 * and the release rules Desktop checks before offering one are in
 * crates/kryoto-repair/src/community.rs; change them together. It opens in
 * place, under the row: no dialog.
 */

export function isCommunityRelease(release: { label?: string | null }): boolean {
  return (release.label ?? '').trim().toLowerCase() === 'community update'
}

const POINT_KEYS = [
  'library.communityBuild.pointOptIn',
  'library.communityBuild.pointChecked',
  'library.communityBuild.pointReviewed',
] as const

export function CommunityBuildInfo() {
  const t = useT()
  const shortText = t('library.communityBuild.short')
  return (
    <details className="group">
      <summary
        title={shortText}
        className="inline-flex cursor-pointer list-none items-center gap-1.5 text-[11px] text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary group-open:text-foreground [&::-webkit-details-marker]:hidden"
      >
        <Info className="size-3.5 shrink-0" aria-hidden />
        {t('library.communityBuild.summary')}
      </summary>
      <div className="mt-1.5 grid gap-1.5 text-[11px] leading-relaxed text-muted-foreground">
        <p className="text-foreground">{shortText}</p>
        <ul className="grid list-disc gap-1 pl-4">
          {POINT_KEYS.map((key) => (
            <li key={key}>{t(key)}</li>
          ))}
        </ul>
        <p>
          {t('library.communityBuild.verified')} {t('library.communityBuild.unverified')}
        </p>
      </div>
    </details>
  )
}
