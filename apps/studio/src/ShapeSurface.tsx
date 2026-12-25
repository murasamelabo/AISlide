import type { ReactNode } from 'react'
import { LIGHTER, shapeParts } from './preset-shapes'
import type { ShapeAdjustment } from './types'

/** A preset shape as the core draws it (`preset_shapes.rs`), in the pixels of its frame. The tip of a callout lies outside it. */
export function ShapeSurface({ preset, fill, stroke, strokeWidth = 2, fillOpacity, adjustments, children, width, height }: { preset: string; fill: string; stroke: string; strokeWidth?: number; fillOpacity?: number; adjustments?: ShapeAdjustment[] | null; children?: ReactNode; width: number; height: number }) {
  return <svg className="preset-shape" viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none" aria-hidden="true">
    {children}
    {shapeParts(preset, width, height, adjustments).map((part, index) => part.fill === 'lighten' && fill === 'none' ? null
      : <path key={index} d={part.d} fill={part.fill === 'normal' ? fill : part.fill === 'lighten' ? '#ffffff' : 'none'} fillOpacity={part.fill === 'lighten' ? LIGHTER * (fillOpacity ?? 1) : fillOpacity}
        stroke={part.stroke ? stroke : 'none'} strokeWidth={strokeWidth} strokeLinejoin="round" />)}
  </svg>
}
