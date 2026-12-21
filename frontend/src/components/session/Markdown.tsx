import { memo, useContext, useRef, useState, type ComponentPropsWithoutRef } from 'react';
import ReactMarkdown, { type Components } from 'react-markdown';
import rehypeHighlight from 'rehype-highlight';
import remarkGfm from 'remark-gfm';
import { localImagePath } from '../../lib/imagePaths';
import { safeUrlTransform } from '../../lib/safeUrl';
import { CopyButton } from '../ui/CopyButton';
import { Lightbox } from './Attachments';
import { SessionImage, SessionImageFetcherContext, TranscriptSessionContext } from './ImagePreviews';
import { splitMarkdownBlocks } from './markdownBlocks';

function CodeBlock({ children, ...props }: ComponentPropsWithoutRef<'pre'>) {
  const preRef = useRef<HTMLPreElement>(null);
  return (
    <div className="code-block group/code relative">
      <pre
        ref={preRef}
        {...props}
        className={props.className ? `!bg-chat-code-surface ${props.className}` : '!bg-chat-code-surface'}
      >
        {children}
      </pre>
      <CopyButton
        text={() => (preRef.current?.textContent ?? '').replace(/\n$/, '')}
        label="Copy code"
        className="absolute right-2 top-2 border border-border/60 bg-surface/85 backdrop-blur-sm can-hover:opacity-0 can-hover:group-hover/code:opacity-100 can-hover:group-focus-within/code:opacity-100 can-hover:focus-visible:opacity-100"
      />
    </div>
  );
}

function AltText({ alt }: { alt?: string }) {
  const text = alt?.trim();
  return text ? <span className="text-muted">{text}</span> : null;
}

function RemoteImage({ src, alt }: { src: string; alt?: string }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" onClick={() => setOpen(true)} aria-label={`Open image ${alt ?? ''}`.trim()} className="inline-block max-w-full cursor-zoom-in align-top">
        <img src={src} alt={alt ?? ''} className="max-h-64 max-w-full object-contain" loading="lazy" />
      </button>
      {open && <Lightbox url={src} onClose={() => setOpen(false)} />}
    </>
  );
}

/**
 * `![caption](/abs/path.png)` is how agents show the user an image: local
 * paths load through the daemon's session image route; http(s) images load
 * directly; anything else degrades to its alt text.
 */
function MarkdownImage({ src, alt }: { src?: string; alt?: string }) {
  const sessionId = useContext(TranscriptSessionContext);
  const fetcher = useContext(SessionImageFetcherContext);
  const raw = typeof src === 'string' ? src : '';
  const local = localImagePath(raw);
  if (local) {
    if (!sessionId || !fetcher) return <AltText alt={alt} />;
    return <SessionImage sessionId={sessionId} path={local} alt={alt} />;
  }
  if (/^https?:\/\//i.test(raw)) return <RemoteImage src={raw} alt={alt} />;
  return <AltText alt={alt} />;
}

const components: Components = {
  img: ({ src, alt }) => <MarkdownImage src={typeof src === 'string' ? src : undefined} alt={alt} />,
  a: ({ node: _node, href, children, ...props }) => {
    if (!href) {
      return <span className="rounded bg-raised px-1.5 py-0.5 font-mono text-[0.86em] text-fg/90">{children}</span>;
    }
    return (
      <a {...props} href={href} target="_blank" rel="noreferrer noopener">
        {children}
      </a>
    );
  },
  pre: ({ node: _node, ...props }) => <CodeBlock {...props} />,
  table: ({ node: _node, ...props }) => (
    <div className="table-wrap">
      <table {...props} />
    </div>
  ),
};

const remarkPlugins = [remarkGfm];
const rehypePlugins = [[rehypeHighlight, { detect: false }]] as const;

const MarkdownBlock = memo(function MarkdownBlock({ text }: { text: string }) {
  return (
    <ReactMarkdown
      remarkPlugins={remarkPlugins}
      rehypePlugins={rehypePlugins as never}
      components={components}
      urlTransform={safeUrlTransform}
      skipHtml
    >
      {text}
    </ReactMarkdown>
  );
});

/**
 * GitHub-flavored markdown with highlight.js code blocks. Agent text is
 * untrusted: raw HTML is skipped (no rehype-raw), link/image URLs are limited
 * to http/https/mailto, and links open in a new context without an opener.
 *
 * Splits content into independent top-level blocks so streaming updates only
 * re-parse and re-highlight the trailing unfinished block.
 */
export const Markdown = memo(function Markdown({ text, className }: { text: string; className?: string }) {
  const blocks = splitMarkdownBlocks(text);
  return (
    <div className={`markdown ${className ?? ''}`}>
      {blocks.map((block, index) => (
        <MarkdownBlock key={index} text={block} />
      ))}
    </div>
  );
});
