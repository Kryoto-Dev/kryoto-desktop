import type { Inbox } from '@/hooks/useInbox'
import { NewDot } from '@/ui/NewDot'

/**
 * The bell's notifications: one markup wherever the list is drawn, in the
 * shell's own page (TitleBar, while the Store is not on screen) or in the menu
 * view over the Store (PopupApp).
 */
export function InboxList({
  inbox,
  onOpen,
  onRead,
  onAll,
  labels,
}: {
  inbox: Inbox
  onOpen: (index: number) => void
  onRead: () => void
  onAll: () => void
  labels?: { title?: string; markRead?: string; seeAll?: string }
}) {
  return (
    <>
      <div className="flex items-center justify-between gap-3 py-1 pl-3 pr-1">
        <span className="min-w-0 flex-1 truncate text-[10px] uppercase tracking-[0.25em] text-primary">{labels?.title ?? 'Notifications'}</span>
        {inbox.unreadCount ? (
          <button
            type="button"
            role="menuitem"
            className="shrink-0 whitespace-nowrap px-2.5 py-1.5 text-[10px] uppercase tracking-wider text-muted-foreground outline-none focus:bg-secondary focus:text-foreground"
            onClick={onRead}
          >
            {labels?.markRead ?? 'Mark all read'}
          </button>
        ) : null}
      </div>
      {inbox.notifications.length === 0 ? (
        <p className="px-3 pb-3 pt-1 text-xs text-muted-foreground">Nothing new.</p>
      ) : (
        inbox.notifications.map((n, i) => (
          <button
            key={n.id}
            type="button"
            role="menuitem"
            onClick={() => onOpen(i)}
            className="flex w-full items-start gap-2.5 px-3 py-2 text-left outline-none focus:bg-secondary"
          >
            <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
              <span className="line-clamp-2 text-xs text-foreground">{n.title}</span>
              <span className="line-clamp-2 text-[11px] leading-snug text-muted-foreground">{n.body}</span>
            </span>
            {n.readAt ? null : <NewDot className="mt-1.5" />}
          </button>
        ))
      )}
      <div className="mt-0.5 border-t border-border pt-0.5">
        <button
          type="button"
          role="menuitem"
          className="w-full px-3 py-2 text-left text-[10px] uppercase tracking-wider text-muted-foreground outline-none focus:bg-secondary focus:text-foreground"
          onClick={onAll}
        >
          {labels?.seeAll ?? 'See all notifications'}
        </button>
      </div>
    </>
  )
}
