package morecat

import com.google.cloud.firestore.{DocumentSnapshot, Firestore, Query}
import java.util.{Map as JavaMap}
import scala.jdk.CollectionConverters.*
import zio.{Task, ZIO}

private[morecat] final case class RestoredDraft(title: String, body: String, sequence: Long)
private[morecat] final case class DraftRevisionConflict(currentSequence: Long)

private[morecat] final class FirestoreDraftEventStore(firestore: Firestore):
  def listDrafts: Task[Map[String, RestoredDraft]] =
    ZIO.attemptBlocking {
      firestore
        .collectionGroup("events")
        .get()
        .get()
        .getDocuments
        .asScala
        .filter(_.getString("type") == "DraftSaved")
        .flatMap { event =>
          event.getReference.getPath.split("/") match
            case Array("articles", articleId, "events", _) =>
              Some(articleId -> toRestoredDraft(event))
            case _ => None
        }
        .groupMapReduce(_._1)(_._2) { (first, second) =>
          if first.sequence >= second.sequence then first else second
        }
    }

  def saveDraft(
      articleId: String,
      expectedSequence: Long,
      title: String,
      body: String
  ): Task[Either[DraftRevisionConflict, Long]] =
    ZIO.attemptBlocking {
      val history = events(articleId)
      firestore
        .runTransaction[Either[DraftRevisionConflict, Long]] { transaction =>
          val latest = transaction
            .get(history.orderBy("sequence", Query.Direction.DESCENDING).limit(1))
            .get()
            .getDocuments
          val currentSequence =
            latest.iterator().asScala.nextOption().fold(0L)(_.getLong("sequence").longValue())
          if currentSequence != expectedSequence then Left(DraftRevisionConflict(currentSequence))
          else
            val nextSequence = currentSequence + 1L
            val _ = transaction.create(
              history.document(nextSequence.toString),
              savedDraft(nextSequence, title, body)
            )
            Right(nextSequence)
        }
        .get()
    }

  def restoreDraft(articleId: String): Task[Option[RestoredDraft]] =
    ZIO.attemptBlocking {
      events(articleId)
        .orderBy("sequence", Query.Direction.DESCENDING)
        .get()
        .get()
        .getDocuments
        .iterator()
        .asScala
        .find(_.getString("type") == "DraftSaved")
        .map(toRestoredDraft)
    }

  private def toRestoredDraft(event: DocumentSnapshot): RestoredDraft =
    RestoredDraft(event.getString("title"), event.getString("body"), event.getLong("sequence"))

  def saveNewDraft(articleId: String, title: String, body: String): Task[Unit] =
    ZIO.attemptBlocking {
      events(articleId)
        .document("1")
        .create(savedDraft(1L, title, body))
        .get()
    }.unit

  private def savedDraft(sequence: Long, title: String, body: String) =
    JavaMap.of[String, AnyRef](
      "type",
      "DraftSaved",
      "sequence",
      java.lang.Long.valueOf(sequence),
      "title",
      title,
      "body",
      body
    )

  private def events(articleId: String) =
    firestore.collection("articles").document(articleId).collection("events")
