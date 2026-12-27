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
            Installing starts nothing. Open Mahcode from your application menu, or run{' '}
            <code>mahcode server start</code>.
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
