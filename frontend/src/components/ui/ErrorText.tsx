import { openSettingsSection } from '../../lib/openSettings';

/** What the daemon answers when a job you started has no model it may use. */
export const CHOOSE_HELPER = 'Choose a helper model first';

/** The way to the helper model setting, as text inside a sentence. */
export function HelperSettingsLink({ label = 'Open Settings', onOpen }: { label?: string; onOpen?: () => void }) {
  return (
    <button
      type="button"
      onClick={() => {
        onOpen?.();
        openSettingsSection('models');
      }}
      className="text-accent underline underline-offset-2"
    >
      {label}
    </button>
  );
}

/** An error message; a missing helper model gets the way to its setting. */
export function ErrorText({ text, onOpen }: { text: string; onOpen?: () => void }) {
  if (!text.includes(CHOOSE_HELPER)) return <>{text}</>;
  return (
    <>
      {CHOOSE_HELPER}. <HelperSettingsLink onOpen={onOpen} />
    </>
  );
}
