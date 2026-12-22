import { Choice, ChoiceGroup, SwitchList, SwitchRow } from '@/ui/Choice'
import { useI18n } from '@/i18n'
import { setBlockMediaAds, setChatProvider, useSites } from '@/lib/sites'

/**
 * Settings, General: which chat Kryoto's chat buttons open (Kryoto's own or
 * Fluxer, saved on the account), and the ad blocker of pinned YouTube and
 * Twitch (this PC only: it is about this PC's views).
 */
export function SitesSettings() {
  const { t } = useI18n()
  const sites = useSites()
  return (
    <>
      <ChoiceGroup label={t('shell.sites.chatProvider')} anchor="chat-provider">
        <Choice selected={sites.chatProvider === 'kryoto'} label={t('shell.sites.chatKryoto')} hint={t('shell.sites.chatKryotoHint')} onSelect={() => void setChatProvider('kryoto')} />
        <Choice selected={sites.chatProvider === 'fluxer'} label={t('shell.sites.chatFluxer')} hint={t('shell.sites.chatFluxerHint')} onSelect={() => void setChatProvider('fluxer')} />
      </ChoiceGroup>
      <SwitchList label={t('shell.sites.title')} anchor="pinned-sites">
        <SwitchRow checked={sites.blockAds} onChange={(v) => void setBlockMediaAds(v)} label={t('shell.sites.blockAds')} hint={t('shell.sites.blockAdsHint')} />
      </SwitchList>
    </>
  )
}
