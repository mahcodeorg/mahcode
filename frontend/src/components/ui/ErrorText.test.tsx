import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ErrorText } from './ErrorText';

describe('ErrorText', () => {
  it('leaves other errors alone', () => {
    expect(renderToStaticMarkup(<ErrorText text="500 boom" />)).toBe('500 boom');
  });

  it('says which utility model is missing and offers the setting', () => {
    const html = renderToStaticMarkup(
      <ErrorText text="400 Choose a utility model first. The Private one is not set." />,
    );
    expect(html).toContain('Choose a utility model first. The Private one is not set. <button');
    expect(html).not.toContain('400');
  });
});
