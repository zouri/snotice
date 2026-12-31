#!/bin/sh
# Offline Windows asset build. FFmpeg must decode the HEVC auxiliary alpha layer.
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for id in speed dragon royal portal; do
    mkdir "$tmp/$id"
    ffmpeg -v error -i "$id.mov" -vf 'fps=20,scale=600:500,format=rgba' "$tmp/$id/%03d.png"
    img2webp -lossy -q 82 -d 50 "$tmp/$id/"*.png -o "$tmp/$id.webp"
    mv "$tmp/$id.webp" "$id.webp"
done
