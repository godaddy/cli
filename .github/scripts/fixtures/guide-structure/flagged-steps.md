# Flagged steps

Each step below breaks one rule of the numbered steps. The test counts the findings by kind.

## Do two things in one step

Run the commands in order.

1. Create the thing. Then check that it exists.
2. Run the command.

## Skip the colon

The command follows the step.

1. Run this command.

   ```sh
   gddy example run
   ```

2. Review the output, which shows:

   - A name.
   - An ID.

3. Run this command.

   - A name.

4. Review the output, which shows
   1. A name.
   2. An ID.

## Mark the optional step

Run the steps in order.

1. Optionally, add a label.
2. Run the command (optional).
3. (_Optional_) Add a label.
4. Add a label (_Optional_).

## Put text between steps

Run the steps in order.

1. Run the first command:

   ```sh
   gddy example one
   ```

   This paragraph explains the first command.

2. Run the second command.

Text at the left margin after the list.

3. Run the third command.

## Put text between repeated markers

Run the steps in order.

1. Run the first command.

   This paragraph explains the first command.

1. Run the second command.
