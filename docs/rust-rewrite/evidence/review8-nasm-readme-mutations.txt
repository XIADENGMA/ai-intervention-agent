# Mutation proof of the guard that ties the NASM note of the READMEs to the release workflow
#
# Script: final/scripts/review8-nasm-mutations.py.txt. Run in a worktree at 62f48208 (the commit that
# added the note and the guard), with the tracked files clean before and after. Each line that starts
# with OK means: the mutation turned the named test red, and the file was restored from a copy byte
# for byte. The last line shows that the tests pass again. The script ran twice with the same result,
# once on the tree before the commit and once on the committed tree; this file is the second run.
# Before that, the first run of the guard test itself had failed with `NameError: name 'yaml' is not
# defined`: the guard used `yaml` and the test file imported it only inside other tests. The commit
# has the import at the top of the file. The command was `python3 review8-nasm-mutations.py <worktree>`
# with the Python environment of the tools (`UV_PROJECT_ENVIRONMENT=/private/tmp/aiia-tools-venv UV_FROZEN=1`).
#
# 5 mutations, 5 OK, 0 WRONG, 0 SKIP.
#
baseline: 248 passed in 2.16s
OK    the English README names another variable: 1 red, restored=True
         FAILED tests/test_docs_say_what_the_code_does.py::TestTheReadmesTellAWindowsBuilderAboutNasm::test_both_readmes_name_the_variable_and_the_tool[README.
OK    the Chinese README names another variable: 1 red, restored=True
         FAILED tests/test_docs_say_what_the_code_does.py::TestTheReadmesTellAWindowsBuilderAboutNasm::test_both_readmes_name_the_variable_and_the_tool[README.
OK    the English README drops the link to NASM: 1 red, restored=True
         FAILED tests/test_docs_say_what_the_code_does.py::TestTheReadmesTellAWindowsBuilderAboutNasm::test_both_readmes_name_the_variable_and_the_tool[README.
OK    the workflow sets the variable to 0 for the wheel step: 1 red, restored=True
         FAILED tests/test_docs_say_what_the_code_does.py::TestTheReadmesTellAWindowsBuilderAboutNasm::test_the_workflow_sets_the_variable_for_the_wheel_step
OK    the workflow sets another variable for the wheel step: 1 red, restored=True
         FAILED tests/test_docs_say_what_the_code_does.py::TestTheReadmesTellAWindowsBuilderAboutNasm::test_the_workflow_sets_the_variable_for_the_wheel_step
after restore: 248 passed in 2.18s
