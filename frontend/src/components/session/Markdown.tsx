import { memo } from 'react';
import ReactMarkdown, { type Components } from 'react-markdown';
import rehypeHighlight from 'rehype-highlight';
import remarkGfm from 'remark-gfm';
import { safeUrlTransform } from '../../lib/safeUrl';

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
