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
      {choice && (
        <ol>
          <li>
            {choice.webkit ? (
              <>
                <p>For the desktop app, get WebKitGTK 4.1:</p>
                <CopyText text={choice.webkit} command />
              </>
            ) : (
              <p>For the desktop app, install the WebKitGTK 4.1 package of your distribution.</p>
            )}
          </li>
          <li>
            <p>Then install mahcode:</p>
            <CopyText text={INSTALL_COMMAND} command />
          </li>
        </ol>
      )}
    </div>
  );
}
