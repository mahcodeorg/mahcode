// ---------------------------------------------------------------------------
// Terminal-style button primitive.
//
// Variants: ghost (default), primary, outline, danger.
// Sizes: sm, md, lg.
// ---------------------------------------------------------------------------

import { forwardRef, type ButtonHTMLAttributes } from "react"
import { clsx, type ClassValue } from "clsx"
import { twMerge } from "tailwind-merge"

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs))
}

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: "ghost" | "primary" | "outline" | "danger"
  size?: "sm" | "md" | "lg"
}

const variantStyles = {
  ghost:
    "bg-transparent text-terminal-text hover:bg-terminal-surface/50 hover:border-terminal-border border-transparent",
  primary:
    "bg-terminal-accent text-terminal-accent-fg hover:bg-cyan-400/90 shadow-[0_0_0_1px_rgba(34,211,238,0.2)]",
  outline:
    "bg-transparent text-terminal-text border border-terminal-border hover:bg-terminal-surface/50",
  danger:
    "bg-transparent text-terminal-danger border border-terminal-danger/40 hover:bg-terminal-danger/10 hover:text-terminal-danger hover:border-terminal-danger",
}

const sizeStyles = {
  sm: "px-2.5 py-1 text-[10px]",
  md: "px-3.5 py-1.5 text-xs",
  lg: "px-5 py-2 text-xs",
}

const baseStyles =
  "inline-flex items-center justify-center rounded font-mono font-medium transition-colors focus:outline-none focus:ring-1 focus:ring-terminal-accent disabled:opacity-50 disabled:pointer-events-none select-none"

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(
  ({ className, variant = "ghost", size = "md", ...props }, ref) => (
    <button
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

Button.displayName = "Button"
