import multiprocessing
import sys

if __name__ == "__main__":
    multiprocessing.freeze_support()
    from app.ui import run
    sys.exit(run(sys.argv[1:]))
