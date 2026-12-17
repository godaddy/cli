# Allowed steps

Every list below follows the rules. The test expects no findings.

## Run the steps

Run the steps in order.

1. Create the thing:

   ```sh
   gddy example create
   ```

2. (_Optional_) Add a label to the thing:

   ```sh
   gddy example label
   ```

3. Review the output, which shows:

   - A name.
   - An ID.

4. Review the numbered output, which shows:

   1. A name.
   2. An ID.

5. Check that the thing exists.

AI assistants: this note is skipped, so it is allowed between steps.

## Run one step

Run the command.

- Run `gddy example list` to see the result.

## Read the order

The CLI checks these places in order:

1. The `--flag` option.
2. The `EXAMPLE_VALUE` environment variable.
3. The saved settings.

## Read the details

Run the steps in order.

1. Create the thing, for example `acme.com` or `example.net`.
2. Check the result in version 1.2 of the output.

This paragraph comes after the last step, so it is a detail and not text between steps.

## Repeat the marker

Run the steps in order.

1. Run the first command.
1. Run the second command.

Text after the list.

1. Run the next command.
