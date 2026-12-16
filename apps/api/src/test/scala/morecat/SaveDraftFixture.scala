package morecat

import com.google.cloud.firestore.FirestoreOptions
import zio.*

object SaveDraftFixture extends ZIOAppDefault:
  def run =
    ZIO.scoped {
      for
        args <- getArgs
        client <- ZIO.acquireRelease(ZIO.attempt {
          FirestoreOptions
            .newBuilder()
            .setProjectId("demo-morecat")
            .setEmulatorHost(sys.env("FIRESTORE_EMULATOR_HOST"))
            .build()
            .getService
        })(client => ZIO.attemptBlocking(client.close()).orDie)
        _ <- new FirestoreDraftEventStore(client).saveNewDraft(args.head, "最初の記事", "こんにちは")
      yield ()
    }
