import { memo, useRef, type ComponentPropsWithoutRef } from 'react';
import ReactMarkdown, { type Components } from 'react-markdown';
import rehypeHighlight from 'rehype-highlight';
import remarkGfm from 'remark-gfm';
import { safeUrlTransform } from '../../lib/safeUrl';
import { CopyButton } from '../ui/CopyButton';

function CodeBlock({ children, ...props }: ComponentPropsWithoutRef<'pre'>) {
  const preRef = useRef<HTMLPreElement>(null);
  return (
    <div className="code-block group/code relative">
      <pre ref={preRef} {...props}>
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

const components: Components = {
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

const rehypePlugins = [[rehypeHighlight, { detect: false }]] as const;

/**
 * GitHub-flavored markdown with highlight.js code blocks. Agent text is
 * untrusted: raw HTML is skipped (no rehype-raw), link/image URLs are limited
 * to http/https/mailto, and links open in a new context without an opener.
 */
export const Markdown = memo(function Markdown({ text, className }: { text: string; className?: string }) {
  return (
    <div className={`markdown ${className ?? ''}`}>
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        rehypePlugins={rehypePlugins as never}
        components={components}
        urlTransform={safeUrlTransform}
        skipHtml
      >
        {text}
      </ReactMarkdown>
    </div>
  );
});
