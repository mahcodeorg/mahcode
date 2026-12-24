/** QR code from the daemon's module rows, with the required quiet zone. */
export function QrImage({ rows }: { rows: string[] }) {
  const size = rows.length + 8;
  const path = rows
    .flatMap((row, y) => [...row].map((cell, x) => (cell === '1' ? `M${x + 4} ${y + 4}h1v1h-1z` : '')))
    .join('');
  return (
    <svg
      viewBox={`0 0 ${size} ${size}`}
      role="img"
      aria-label="QR code that opens the bot in Telegram"
      shapeRendering="crispEdges"
      className="h-48 w-48 shrink-0 rounded-xl bg-white"
    >
      <path d={path} fill="#000" />
    </svg>
  );
}
