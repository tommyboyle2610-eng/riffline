import { HTMLAttributes } from 'react'
/** Frosted panel. The background behind it is already smooth, so bending it at the rim cost frames without showing. */
export const Glass = ({ className = '', ...p }: HTMLAttributes<HTMLDivElement>) => <div className={`glass ${className}`} {...p} />
