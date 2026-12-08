#!/bin/sh
# Download count of every release asset (GitHub keeps them; Haze sends nothing for this).
gh api repos/wiktor-jozwiak/haze/releases --paginate \
  --jq '.[] | .tag_name, (.assets[] | "  \(.name)  \(.download_count)")'
