// ---------------------------------------------------------------------------
// Subtle status badge primitive.
//
// Variants: running, idle, interrupted, overseer, subagent.
// Sizes: sm, md.
// ---------------------------------------------------------------------------

import { forwardRef, type HTMLAttributes } from "react"
import { clsx, type ClassValue } from "clsx"
import { twMerge } from "tailwind-merge"

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs))
}

export interface BadgeProps extends HTMLAttributes<HTMLSpanElement> {
  variant?:
    | "running"
    | "idle"
    | "completed"
    | "failed"
    | "interrupted"
    | "overseer"
    | "subagent"
  size?: "sm" | "md"
}

const variantStyles = {
  running:
    "border-terminal-accent/40 bg-terminal-accent/10 text-terminal-accent",
  idle:
    "border-terminal-border/60 bg-terminal-surface/40 text-terminal-muted",
  completed:
    "border-green-400/40 bg-green-400/10 text-green-400",
  failed:
    "border-red-400/40 bg-red-400/10 text-red-400",
  interrupted:
    "border-terminal-danger/40 bg-terminal-danger/10 text-terminal-danger",
  overseer:
    "border-cyan-400/40 bg-cyan-400/10 text-cyan-400",
  subagent:
    "border-purple-500/40 bg-purple-500/10 text-purple-400",
}

const sizeStyles = {
  sm: "px-2 py-0.5 text-[9px]",
  md: "px-2.5 py-0.5 text-[10px]",
}

const baseStyles =
  "inline-flex items-center rounded-full border font-mono font-medium uppercase tracking-tighter select-none"

export const Badge = forwardRef<HTMLSpanElement, BadgeProps>(
  ({ className, variant = "idle", size = "md", ...props }, ref) => (
    <span
      ref={ref}
      className={cn(
        baseStyles,
        variantStyles[variant],
        sizeStyles[size],
        className,
      )}
      {...props}
    />
  ),
)

Badge.displayName = "Badge"
