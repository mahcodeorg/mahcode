import { useState } from 'react';
import { INSTALL_COMMAND, LINUX_CHOICES, type LinuxChoiceId } from '../content/downloadLinks';
import { CopyText } from './CopyText';

export function LinuxChooser({ detected }: { detected: LinuxChoiceId | null }) {
  const [picked, setPicked] = useState(detected);
  const choice = LINUX_CHOICES.find(({ id }) => id === picked);

  return (
    <div className="linux">
      <fieldset>
        <legend>Which Linux?</legend>
        {LINUX_CHOICES.map(({ id, name }) => (
          <label key={id}>
            <input type="radio" name="linux" checked={id === picked} onChange={() => setPicked(id)} />
            {name}
          </label>
        ))}
      </fieldset>
      <ol>
        {choice && (
          <li>
            <p>Optional, for the desktop app: if you don't have WebKitGTK 4.1 yet, add it first.</p>
            {choice.webkit ? (
              <CopyText text={choice.webkit} command />
            ) : (
              <p>It is in your distribution's packages.</p>
            )}
          </li>
        )}
        <li>
          <p>Install mahcode:</p>
          <CopyText text={INSTALL_COMMAND} command />
        </li>
      </ol>
    </div>
  );
}
