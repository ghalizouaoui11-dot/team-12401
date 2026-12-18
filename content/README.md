# Editing the website content

Everything visitors read lives in this folder as plain text files. You do not need to touch any Rust code. The server checks all files when it starts and refuses to start, with a clear message, if something is missing or wrong. Restart the server after each change.

Anything written as `[TODO: ...]` (or `[TODO : ...]` in French) is a placeholder still waiting for real content. The server lists them in its log at start-up.

## site.toml: team-wide facts

Team number, team name (`Placeholder`), city/country names, school affiliation (`Casablanca American School`), the Instagram link and handle, the contact email shown on the site, and the default language (`fr` or `en`). The default language is used when a visitor's browser language is neither French nor English, for the 404 page of an unknown address, and as the `x-default` language for search engines. The Instagram link must start with `https://`.

## en.toml and fr.toml: all the text

Every sentence on the site, in English and in French. Both files must contain exactly the same keys, and no text may be empty. The `[[home.highlights]]` blocks must be exactly three, and `[[home.hero_stats]]` must be exactly four. Edit the text between the quotes only, and keep the keys on the left unchanged.

## team.toml: members and mentors

Add one `[[members]]` or `[[mentors]]` block per person with `name`, `role_en` and `role_fr`.

To add a photo, copy the picture into `static/img/` (a square WebP or JPEG about 400 pixels wide works well) and add a line to that person's block, for example:

    photo = "img/amina.webp"

Without a `photo` line a neutral placeholder picture is shown.

## sponsors.toml: tiers, brochures and sponsors

- `[[tiers]]` blocks define the sponsorship levels: `id` (short, lowercase, used by the contact form, so avoid changing it), the names in both languages, `price_en` and `price_fr`, and the lists of perks in both languages.
- To list a current sponsor, add a block at the end of the file:

      [[current]]
      name = "Acme"
      logo = "img/acme.webp"
      url = "https://acme.example"
      tier = "gold"

  The `tier` must be the `id` of an existing tier. `url` is optional.

## Replacing the brochures

Replace `static/docs/sponsorship-en.pdf` and `static/docs/sponsorship-fr.pdf` with the real files, keeping the same file names. To use different names, update `brochure_en` and `brochure_fr` in `sponsors.toml`.

## Changing the Instagram link

Edit `instagram_url` and `instagram_handle` in `site.toml`, then restart the server.