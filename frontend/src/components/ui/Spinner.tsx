// ---------------------------------------------------------------------------
// Animated terminal status spinner primitive.
// ---------------------------------------------------------------------------

import { type SVGProps } from "react"

export interface SpinnerProps extends SVGProps<SVGSVGElement> {
  size?: number | string
}

export const Spinner = ({
  size = 24,
  className,
  ...props
}: SpinnerProps): JSX.Element => (
  <svg
    className={className}
    width={size}
    height={size}
    viewBox="0 0 24 24"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    {...props}
  >
    <circle
      cx="12"
      cy="12"
      r="9"
      stroke="currentColor"
      strokeWidth="2"
      strokeDasharray="56"
      className="text-terminal-accent animate-spin"
    />
  </svg>
)
