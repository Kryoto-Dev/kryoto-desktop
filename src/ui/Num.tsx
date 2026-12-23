import { useState, type ReactNode } from 'react'

/**
 * kryo.to's components/ui/num.tsx, copied. A number people watch change (a balance, a count of reactions, a badge):
 * when it does, the new one comes in from the side it moved to (`.kx-num`,
 * styles/motion.css). `children` is how it is written, where that is not the number
 * itself. The first one never moves.
 */
export function Num({ value, children }: { value: number; children?: ReactNode }) {
  const [last, setLast] = useState<{ value: number; way?: 'up' | 'down' }>({ value })
  if (!Object.is(last.value, value)) setLast({ value, way: value > last.value ? 'up' : 'down' })
  return (
    <span key={value} className="kx-num" data-way={last.way}>
      {children ?? value}
    </span>
  )
}
