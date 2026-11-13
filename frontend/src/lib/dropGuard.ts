// A file dropped outside a drop target must never navigate the page (or the
// macOS WKWebView / Android WebView) away from the app.

export function installDropGuard(target: Pick<Window, 'addEventListener'> = window): void {
  const block = (event: DragEvent) => {
    if (Array.from(event.dataTransfer?.types ?? []).includes('Files')) event.preventDefault();
  };
  target.addEventListener('dragover', block);
  target.addEventListener('drop', block);
}
