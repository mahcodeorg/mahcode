import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react"
import ReactMarkdown from "react-markdown"
import remarkGfm from "remark-gfm"
import { ArrowLeft, ExternalLink, Globe2, Search, ShieldAlert } from "lucide-react"
import { api } from "@/api/client"
import { Button } from "@/components/ui/Button"
import { Spinner } from "@/components/ui/Spinner"
import type { WebFetchResponse, WebSearchResponse, WebSearchResult, WebStatus } from "@/types"

const INITIAL_STATUS: WebStatus = { status: "installing" }

export function WebView(): JSX.Element {
  const [status, setStatus] = useState<WebStatus>(INITIAL_STATUS)
  const [statusError, setStatusError] = useState<string | null>(null)
  const [query, setQuery] = useState("")
  const [search, setSearch] = useState<WebSearchResponse | null>(null)
  const [searching, setSearching] = useState(false)
  const [searchError, setSearchError] = useState<string | null>(null)
  const [selected, setSelected] = useState<WebSearchResult | null>(null)
  const [page, setPage] = useState<WebFetchResponse | null>(null)
  const [reading, setReading] = useState(false)
  const [pageError, setPageError] = useState<string | null>(null)
  const [loadingMore, setLoadingMore] = useState(false)
  const [screenshotUrl, setScreenshotUrl] = useState<string | null>(null)
  const [capturingScreenshot, setCapturingScreenshot] = useState(false)
  const [screenshotError, setScreenshotError] = useState<string | null>(null)
  const pageGeneration = useRef(0)
  const loadingMoreRef = useRef(false)
  const screenshotGeneration = useRef(0)

  useEffect(() => {
    if (screenshotUrl === null) return
    return () => URL.revokeObjectURL(screenshotUrl)
  }, [screenshotUrl])

  const refreshStatus = useCallback(async (): Promise<void> => {
    try {
      setStatus(await api.fetchWebStatus())
      setStatusError(null)
    } catch (error) {
      setStatus({ status: "unavailable" })
      setStatusError(error instanceof Error ? error.message : "Web search status is unavailable")
    }
  }, [])

  useEffect(() => {
    void refreshStatus()
    if (status.status !== "installing") return
    const timer = window.setInterval(() => {
      void refreshStatus()
    }, 3000)
    return () => window.clearInterval(timer)
  }, [refreshStatus, status.status])

  const submitSearch = async (event: FormEvent<HTMLFormElement>): Promise<void> => {
    event.preventDefault()
    const trimmed = query.trim()
    if (!trimmed || searching || status.status !== "ready") return
    setSearching(true)
    setSearchError(null)
    setSearch(null)
    setSelected(null)
    setPage(null)
    setPageError(null)
    try {
      setSearch(await api.searchWeb(trimmed))
    } catch (error) {
      setSearchError(error instanceof Error ? error.message : "Search failed")
    } finally {
      setSearching(false)
    }
  }

  const openResult = async (result: WebSearchResult): Promise<void> => {
    const generation = ++pageGeneration.current
    screenshotGeneration.current += 1
    setScreenshotUrl(null)
    setScreenshotError(null)
    setCapturingScreenshot(false)
    loadingMoreRef.current = false
    setLoadingMore(false)
    setSelected(result)
    setPage(null)
    setPageError(null)
    setReading(true)
    try {
      const response = await api.fetchWebPage(result.url)
      if (generation === pageGeneration.current) setPage(response)
    } catch (error) {
      if (generation === pageGeneration.current) {
        setPageError(error instanceof Error ? error.message : "Could not read this page")
      }
    } finally {
      if (generation === pageGeneration.current) setReading(false)
    }
  }

  const loadMore = async (): Promise<void> => {
    if (page?.next_offset == null || !selected || loadingMoreRef.current) return
    const generation = pageGeneration.current
    loadingMoreRef.current = true
    setLoadingMore(true)
    setPageError(null)
    try {
      const continuation = await api.fetchWebPage(selected.url, page.next_offset)
      if (generation === pageGeneration.current) {
        setPage((current) => current === null ? continuation : {
          ...continuation,
          content: [current.content, continuation.content].filter(Boolean).join("\n\n"),
          warnings: [...new Set([...current.warnings, ...continuation.warnings])],
        })
      }
    } catch (error) {
      if (generation === pageGeneration.current) {
        setPageError(error instanceof Error ? error.message : "Could not load more page content")
      }
    } finally {
      if (generation === pageGeneration.current) {
        loadingMoreRef.current = false
        setLoadingMore(false)
      }
    }
  }

  const returnToResults = (): void => {
    pageGeneration.current += 1
    screenshotGeneration.current += 1
    setScreenshotUrl(null)
    setScreenshotError(null)
    setCapturingScreenshot(false)
    loadingMoreRef.current = false
    setLoadingMore(false)
    setSelected(null)
    setPage(null)
    setPageError(null)
  }

  const captureScreenshot = async (): Promise<void> => {
    if (!selected || capturingScreenshot) return
    const generation = ++screenshotGeneration.current
    setCapturingScreenshot(true)
    setScreenshotError(null)
    setScreenshotUrl(null)
    try {
      const image = await api.fetchWebScreenshot(selected.url)
      if (generation === screenshotGeneration.current) {
        setScreenshotUrl(URL.createObjectURL(image))
      }
    } catch (error) {
      if (generation === screenshotGeneration.current) {
        setScreenshotError(error instanceof Error ? error.message : "Could not capture this page")
      }
    } finally {
      if (generation === screenshotGeneration.current) setCapturingScreenshot(false)
    }
  }

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-hidden" aria-label="Web search">
      <header className="flex flex-wrap items-center justify-between gap-3 border-b border-terminal-border px-5 py-4">
        <div>
          <h1 className="font-sans text-lg font-semibold text-terminal-text">Web</h1>
          <p className="text-[11px] text-terminal-muted">Search sources and read pages inside mahcode.</p>
        </div>
        <ProviderStatus status={status} error={statusError} />
      </header>

      <div className="min-h-0 flex-1 overflow-y-auto scrollbar-thin">
        <div className="mx-auto w-full max-w-4xl px-5 py-5">
          <form onSubmit={(event) => void submitSearch(event)} className="flex gap-2" role="search">
            <label className="sr-only" htmlFor="web-query">Search the web</label>
            <div className="relative min-w-0 flex-1">
              <Search aria-hidden="true" size={15} className="absolute left-3 top-1/2 -translate-y-1/2 text-terminal-muted" />
              <input
                id="web-query"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="Search the web…"
                className="w-full rounded border border-terminal-border bg-terminal-surface py-2.5 pl-9 pr-3 font-mono text-xs text-terminal-text outline-none placeholder:text-terminal-muted focus:border-terminal-accent focus:ring-1 focus:ring-terminal-accent"
              />
            </div>
            <Button type="submit" variant="primary" disabled={searching || status.status !== "ready" || !query.trim()}>
              {searching ? <Spinner size={14} /> : "search"}
            </Button>
          </form>

          {searchError && <InlineNotice variant="error">{searchError}</InlineNotice>}
          {!selected && search && !searching && <>
            {search.degraded && <InlineNotice variant="warning">Some search sources were unavailable. Results may be incomplete.</InlineNotice>}
            {search.warnings.map((warning, index) => <InlineNotice key={`${index}-${warning}`} variant="warning">{warning}</InlineNotice>)}
            <div className="mb-3 mt-6 flex items-center justify-between">
              <h2 className="text-[11px] font-semibold uppercase tracking-wider text-terminal-muted">
                {search.results.length} results for “{search.query}”
              </h2>
            </div>
            {search.results.length === 0 ? <EmptyState>Nothing matched this search. Try a broader phrase.</EmptyState> : (
              <div className="space-y-2">
                {search.results.map((result, index) => (
                  <article key={`${result.url}-${index}`} className="rounded border border-terminal-border bg-terminal-surface/40 p-4 transition-colors hover:border-terminal-accent/40">
                    <button type="button" onClick={() => void openResult(result)} className="block w-full text-left focus:outline-none focus:ring-1 focus:ring-terminal-accent" aria-label={`Read ${result.title}`}>
                      <span className="mb-1 block truncate text-[10px] text-terminal-accent">{result.url}</span>
                      <span className="flex items-start justify-between gap-3">
                        <span className="font-sans text-sm font-medium text-terminal-text">{result.title || result.url}</span>
                        <ExternalLink size={13} aria-hidden="true" className="mt-1 shrink-0 text-terminal-muted" />
                      </span>
                      {result.snippet && <span className="mt-2 block text-xs leading-relaxed text-terminal-muted">{result.snippet}</span>}
                      {(result.source_type || result.consensus !== undefined) && <span className="mt-3 flex gap-2 text-[10px] text-terminal-muted">
                        {result.source_type && <span className="rounded border border-terminal-border px-1.5 py-0.5">{result.source_type}</span>}
                        {result.consensus !== undefined && <span className="rounded border border-terminal-border px-1.5 py-0.5">{typeof result.consensus === "number" ? `${result.consensus} sources agree` : result.consensus}</span>}
                      </span>}
                    </button>
                  </article>
                ))}
              </div>
            )}
          </>}

          {selected && <div className="mt-2">
            <Button type="button" variant="ghost" size="sm" onClick={returnToResults} className="mb-4 -ml-2">
              <ArrowLeft size={13} aria-hidden="true" className="mr-1.5" /> Back to results
            </Button>
            {reading && <div className="flex items-center gap-2 py-10 text-xs text-terminal-muted" role="status"><Spinner size={16} /> Reading page…</div>}
            {pageError && <InlineNotice variant="error">{pageError}</InlineNotice>}
            {page && <article>
              <header className="mb-5 border-b border-terminal-border pb-4">
                <h2 className="font-sans text-xl font-semibold text-terminal-text">{page.title || selected.title}</h2>
                <a href={page.url} target="_blank" rel="noreferrer" className="mt-2 inline-flex max-w-full items-center gap-1.5 truncate text-[11px] text-terminal-accent">
                  <span className="truncate">{page.url}</span><ExternalLink size={12} aria-label="Opens in a new tab" />
                </a>
                <div className="mt-3">
                  <Button type="button" variant="outline" size="sm" onClick={() => void captureScreenshot()} disabled={capturingScreenshot}>
                    {capturingScreenshot ? <><Spinner size={13} /> <span className="ml-2">capturing</span></> : "capture screenshot"}
                  </Button>
                </div>
              </header>
              {screenshotError && <InlineNotice variant="error">{screenshotError}</InlineNotice>}
              {screenshotUrl && <figure className="mb-6 overflow-hidden rounded border border-terminal-border bg-terminal-surface">
                <img src={screenshotUrl} alt={`Screenshot of ${page.title || selected.title || page.url}`} className="block h-auto max-h-[70vh] w-full object-contain object-top" />
                <figcaption className="border-t border-terminal-border px-3 py-2 text-[10px] text-terminal-muted">Page screenshot · {page.url}</figcaption>
              </figure>}
              {page.warnings.map((warning, index) => <InlineNotice key={`${index}-${warning}`} variant="warning">{warning}</InlineNotice>)}
              <div className="prose prose-invert prose-sm max-w-none break-words text-terminal-text prose-headings:font-sans prose-headings:text-terminal-text prose-p:text-terminal-text prose-a:text-terminal-accent prose-pre:overflow-x-auto prose-pre:border prose-pre:border-terminal-border prose-pre:bg-terminal-surface prose-code:text-terminal-accent">
                <ReactMarkdown remarkPlugins={[remarkGfm]}>{page.content}</ReactMarkdown>
              </div>
              {!page.content_complete && <div className="mt-6 border-t border-terminal-border pt-4">
                <p className="mb-3 text-[11px] text-terminal-muted">This page was only partially retrieved.</p>
                {page.next_offset != null ? <Button type="button" variant="outline" onClick={() => void loadMore()} disabled={loadingMore}>
                  {loadingMore ? <><Spinner size={13} /> <span className="ml-2">loading more</span></> : "load more content"}
                </Button> : <span className="text-[11px] text-terminal-muted">No further content is available.</span>}
              </div>}
            </article>}
          </div>}

          {!search && !searching && !searchError && <EmptyState>
            <Globe2 size={22} aria-hidden="true" className="mb-2 text-terminal-accent" />
            Enter a query to find pages, then open a result to read it here.
          </EmptyState>}
          {searching && <div role="status" className="flex items-center justify-center gap-2 py-12 text-xs text-terminal-muted"><Spinner size={16} /> Searching the web…</div>}
        </div>
      </div>
    </section>
  )
}

function ProviderStatus({ status, error }: { status: WebStatus; error: string | null }): JSX.Element {
  if (status.status === "ready") return <div className="flex items-center gap-2 text-[10px] text-terminal-accent" role="status">
    <span className="h-1.5 w-1.5 rounded-full bg-terminal-accent" /> Search ready{status.version ? ` · ${status.version}` : ""}
  </div>
  if (status.status === "installing") return <div className="flex items-center gap-2 text-[10px] text-terminal-muted" role="status"><Spinner size={12} /> Preparing web search…</div>
  const message = status.message || error || "Web search is unavailable"
  const recovery = message.toLowerCase().includes("restart") ? "" : " Restart the mahcode daemon to retry."
  return <div className="flex max-w-sm items-center gap-2 text-[10px] text-terminal-danger" role="status">
    <ShieldAlert size={13} aria-hidden="true" /> <span>{message}{recovery}</span>
  </div>
}

function InlineNotice({ children, variant }: { children: string; variant: "warning" | "error" }): JSX.Element {
  const styles = variant === "error"
    ? "border-terminal-danger/30 bg-terminal-danger/5 text-terminal-danger"
    : "border-amber-500/20 bg-amber-500/5 text-amber-200/80"
  return <div className={`mt-3 rounded border px-3 py-2 text-[11px] ${styles}`} role={variant === "error" ? "alert" : "status"}>{children}</div>
}

function EmptyState({ children }: { children: ReactNode }): JSX.Element {
  return <div className="flex min-h-48 flex-col items-center justify-center py-10 text-center text-xs text-terminal-muted">{children}</div>
}
