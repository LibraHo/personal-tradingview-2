"""Compatibility entry for older Compose files."""
import subprocess


def check():
    subprocess.run(['nas-market-run', 'health-combined'], check=True)


if __name__ == '__main__':
    check()
