import { openSettingsSection } from '../../lib/openSettings';

/** How the daemon starts its answer when a job you started has no model. */
export const CHOOSE_UTILITY = 'Choose a utility model first';

const NEEDED = new RegExp(`${CHOOSE_UTILITY}(\\. The (General|Private) one is not set)?`);

/** The way to the utility model setting, as text inside a sentence. */
export function UtilitySettingsLink({ label = 'Open Settings', onOpen }: { label?: string; onOpen?: () => void }) {
  return (
    <button
      type="button"
      onClick={() => {
        onOpen?.();
        openSettingsSection('utility');
      }}
      className="text-accent underline underline-offset-2"
    >
      {label}
    </button>
  );
}

/** An error message; a missing utility model says which and links to it. */
export function ErrorText({ text, onOpen }: { text: string; onOpen?: () => void }) {
  const needed = NEEDED.exec(text);
  if (!needed) return <>{text}</>;
  return (
    <>
      {needed[0]}. <UtilitySettingsLink onOpen={onOpen} />
    </>
  );
}
