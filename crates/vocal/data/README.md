# English pronunciations

The gzipped file contains the original Carnegie Mellon University dictionary from [cmusphinx/cmudict at 74790861f652b15e4ac49015a90074ad62a27690](https://github.com/cmusphinx/cmudict/tree/74790861f652b15e4ac49015a90074ad62a27690). See LICENSE for the distribution terms. Reproduce from the repository root with

```sh
curl -fsSL https://raw.githubusercontent.com/cmusphinx/cmudict/74790861f652b15e4ac49015a90074ad62a27690/cmudict.dict | gzip -n -9 > crates/vocal/data/cmudict.dict.gz
```

The build indexes each default reading and excludes alternate readings and editorial comments.
