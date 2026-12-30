"""Capture Dimensions' real Workspace interaction matrix with a local Ply checkout."""

import argparse
import os
from pathlib import Path
import shutil
import subprocess


ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / 'app'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path, help='new local capture directory')
    parser.add_argument('--icons', type=Path, default=APP / 'build/macos/Build/Products/Debug/Dimensions.app/Contents/Resources/icons',
                        help='icons directory of a built Dimensions app')
    args = parser.parse_args()
    cli = Path(os.environ.get('PLY_CLI', ROOT.parent / 'ply/dist/matrix-cli.js')).resolve()
    flutter = shutil.which('flutter')
    if not cli.is_file() or not flutter or not shutil.which('node'):
        parser.error('Install Node 22.12+, Flutter and set PLY_CLI to the local matrix-cli.js')
    if not args.icons.is_dir():
        parser.error('Build Dimensions first or pass --icons from an existing build')
    sdk = Path(flutter).resolve().parent
    font = sdk / 'cache/artifacts/material_fonts/Roboto-Regular.ttf'
    env = dict(os.environ, DIMENSIONS_TEST_ICONS=str(args.icons.resolve()))
    env.pop('DIMENSIONS_TEST_FONT', None)
    command = ['node', str(cli), 'flutter', 'capture', str(args.output.resolve()),
               'test/preferences_patch_test.dart', '--timeout', '120', '--fonts']
    for family in ['monospace', '.AppleSystemUIFont', 'CupertinoSystemText', 'CupertinoSystemDisplay', 'Ahem']:
        command.extend(['--font', f'{family}={font}'])
    raise SystemExit(subprocess.run(command, cwd=APP, env=env).returncode)


if __name__ == '__main__':
    main()
