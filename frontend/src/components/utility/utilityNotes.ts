// Where the text goes when a utility model works on a chat. A claim is made only
// where the provider's own published pages make it.

export interface PrivacyNote {
  text: string;
  links: { label: string; href: string }[];
  /** The note says the text is recorded or may train models. */
  keepsText?: boolean;
}

export const KILO_TERMS = 'https://kilo.ai/docs/gateway/models-and-providers';
export const NVIDIA_TERMS =
  'https://assets.ngc.nvidia.com/products/api-catalog/legal/NVIDIA%20API%20Trial%20Terms%20of%20Service.pdf';
export const OPENCODE_GO_TERMS = 'https://opencode.ai/docs/go/';
export const DEEPSEEK_PRIVACY =
  'https://cdn.deepseek.com/policies/en-US/deepseek-privacy-policy.html';

/** OpenCode Go's DeepSeek models whose retention its privacy table lists. */
const GO_LISTED_DEEPSEEK = ['deepseek-v4.1-flash', 'deepseek-v4-pro'];

/** Free tiers known to record text. Mirrors `utility_choice::records_text`. */
export function recordsText(model: string): boolean {
  return (
    /^kilo\/.*(?:[:/-]free|-contributor)(?:#[^/]*)?$/.test(model) ||
    model.startsWith('opencode-free/') ||
    (model.startsWith('opencode/') && model.endsWith('-free'))
  );
}

/** A free model by its id, whichever provider or gateway it comes through. What
 * such a service keeps is unknown, so none is suggested for Private work. */
export function isFreeModel(model: string): boolean {
  return /(?:[:/-]free(?![a-z0-9])|big-pickle)/i.test(model);
}

export const FREE_PRIVATE_WARNING =
  'This is a free model reached through a gateway and may record text. Check its terms, or choose another for Private.';

export function privacyNote(model: string): PrivacyNote {
  if (model.startsWith('kilo/nvidia/') && model.endsWith(':free')) {
    return {
      keepsText: true,
      text: 'Text is sent to Kilo and on to NVIDIA. NVIDIA offers this model as a free trial: it records what is sent, may use it to improve its products, and asks you not to send personal or confidential information. Not for private or work code.',
      links: [
        { label: 'What Kilo says', href: KILO_TERMS },
        { label: 'NVIDIA’s trial terms', href: NVIDIA_TERMS },
      ],
    };
  }
  if (model.startsWith('kilo/kilo-auto/') && recordsText(model)) {
    return {
      keepsText: true,
      text: 'Text is sent to Kilo, which passes it to one of several companies’ free models, NVIDIA’s among them, and the choice changes. Kilo says they may log it and use it to improve their services. Not for private or work code.',
      links: [
        { label: 'What Kilo says', href: KILO_TERMS },
        { label: 'NVIDIA’s trial terms', href: NVIDIA_TERMS },
      ],
    };
  }
  if (model.startsWith('kilo/')) {
    return {
      keepsText: true,
      text: 'Text is sent to Kilo and to the company running the model. Free services may record it. Not for private or work code.',
      links: [{ label: 'What Kilo says', href: KILO_TERMS }],
    };
  }
  const [provider, slug = ''] = model.split('/');
  if (provider === 'opencode-go' && GO_LISTED_DEEPSEEK.some((id) => slug.startsWith(id)) && !slug.includes('fast')) {
    return {
      text: 'OpenCode Go lists zero retention for this model, under an agreement it renews monthly. Its pages do not say whether text is used for training.',
      links: [{ label: 'What OpenCode Go says', href: OPENCODE_GO_TERMS }],
    };
  }
  if (provider === 'deepseek') {
    return {
      keepsText: true,
      text: 'DeepSeek’s privacy policy says it may use text to train and improve its models, stores data in China, and gives no fixed time for keeping it.',
      links: [{ label: 'DeepSeek’s privacy policy', href: DEEPSEEK_PRIVACY }],
    };
  }
  return { text: `Text is sent to your “${provider}” provider, under its terms.`, links: [] };
}
