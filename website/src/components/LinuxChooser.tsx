import { Download } from 'lucide-react';
import { useState } from 'react';
import {
  DOWNLOAD_LINKS,
  INSTALL_COMMAND,
  LINUX_CHOICES,
  type LinuxChoiceId,
} from '../content/downloadLinks';
import { useRelease } from '../lib/latestRelease';
import { CopyText } from './CopyText';
import { Icon } from './Icon';

export function LinuxChooser({ detected }: { detected: LinuxChoiceId | null }) {
  const [picked, setPicked] = useState(detected);
  const choice = LINUX_CHOICES.find(({ id }) => id === picked);
  const linux = useRelease()?.linux;
  const files = picked && picked !== 'other' ? (linux?.[picked] ?? []) : [];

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
      {choice?.pkg && files.length > 0 && (
        <div className="linux__package">
          <p>{choice.pkg.about}</p>
          {files.map(({ cpu, file, url }) => (
            <div key={file}>
              <a className="download__button" href={url}>
                <Icon of={Download} size={20} />
                Download for {cpu}
              </a>
              <p>Then run this in the folder you downloaded it to:</p>
              <CopyText text={`${choice.pkg!.install} ./${file}`} command />
            </div>
          ))}
          <p>
            Installing starts nothing. Start the background service with{' '}
            <code>mahcode server start</code>, then run <code>mahcode tui</code> (or connect from
            the native app on another device).
          </p>
          <p>
            To update, install the newer package the same way, then run{' '}
            <code>mahcode server restart</code>. <code>mahcode update</code> doesn't update packages.
          </p>
          <p>
            Already installed with the command below?{' '}
            <a href={DOWNLOAD_LINKS.linuxPackagesGuideUrl}>Remove that first</a>.
          </p>
          <p>Or install with one command instead:</p>
        </div>
      )}
      <ol>
        <li>
          <p>
            Install the background service and terminal app. On Linux there is no prebuilt desktop
            app yet: build the native desktop app from source, or connect from a Mac or phone
            through a relay.
          </p>
          <CopyText text={INSTALL_COMMAND} command />
        </li>
      </ol>
    </div>
  );
}
