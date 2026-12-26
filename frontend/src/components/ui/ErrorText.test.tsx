import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ErrorText } from './ErrorText';

describe('ErrorText', () => {
  it('leaves other errors alone', () => {
    expect(renderToStaticMarkup(<ErrorText text="500 boom" />)).toBe('500 boom');
  });

  it('offers the setting when a helper model is missing', () => {
    const html = renderToStaticMarkup(<ErrorText text="400 Choose a helper model first" />);
    expect(html).toContain('Choose a helper model first. <button');
    expect(html).not.toContain('400');
  });
});
